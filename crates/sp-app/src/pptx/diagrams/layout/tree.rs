//! A diagram's tree: each point's box with those of the points under it below or beside it, and the
//! lines between them.

use super::*;

/// Where the boxes under a point stand to it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Below,
    Above,
    Right,
    Left,
}

impl<'a> Layout<'a> {
    fn param(&self, shape: usize, name: &str) -> &'a str {
        self.shapes[shape].params.get(name).copied().unwrap_or("")
    }

    fn put(&mut self, shape: usize, (x, y): (f64, f64)) {
        (self.shapes[shape].x, self.shapes[shape].y) = (x, y);
    }

    /// The box of a point in the tree, which has those under it in the same shape.
    fn own_box(&self, root: usize) -> Option<usize> {
        self.shapes[root].kids.iter().copied().find(|kid| !matches!(self.shapes[*kid].way, Way::Under | Way::Joint))
    }

    /// The middle of the point's own box, seen from the shape it is in.
    fn box_middle(&self, root: usize) -> (f64, f64) {
        let own = self.own_box(root).map(|own| self.middle_of(own));
        let (x, y, ..) = own.unwrap_or_else(|| {
            let (w, h) = self.shapes[root].size();
            (w / 2.0, h / 2.0, w, h)
        });
        (x + self.shapes[root].x, y + self.shapes[root].y)
    }

    /// The boxes under a point beside or below each other, as large as they are. Gives where the line to
    /// them comes from, across and down.
    pub(super) fn side_by_side(&mut self, shape: usize) {
        let items: Vec<usize> = self.items(shape);
        let known = |what: &str| self.shapes[shape].known.get(what).copied().unwrap_or(0.0);
        let (gap, second) = (known("sibSp"), known("secSibSp"));
        let (to, align) = (self.param(shape, "linDir"), self.param(shape, "chAlign"));
        let backwards = matches!(to, "fromR" | "fromB");
        let sizes: Vec<(f64, f64)> = items.iter().map(|item| self.shapes[*item].size()).collect();
        let (wide, high) =
            (sizes.iter().map(|s| s.0).fold(0.0, f64::max), sizes.iter().map(|s| s.1).fold(0.0, f64::max));
        let mut from = 0.0;
        let all = if self.shapes[shape].params.contains_key("secLinDir") {
            // Two and two, on both sides of the line from above.
            let left = sizes.iter().step_by(2).map(|s| s.0).fold(0.0, f64::max);
            for (nth, pair) in items.chunks(2).enumerate() {
                self.put(pair[0], (left - sizes[nth * 2].0, from));
                if let Some(other) = pair.get(1) {
                    self.put(*other, (left + gap, from));
                }
                from += sizes[nth * 2..].iter().take(2).map(|s| s.1).fold(0.0, f64::max) + second;
            }
            let right = sizes.iter().skip(1).step_by(2).map(|s| s.0).fold(0.0, f64::max);
            (left + gap + right, (from - second).max(0.0))
        } else {
            let down = matches!(to, "fromT" | "fromB");
            for nth in 0..items.len() {
                let nth = if backwards { items.len() - 1 - nth } else { nth };
                let (w, h) = sizes[nth];
                let across = match (down, align) {
                    (true, "r") => wide - w,
                    (false, "b") => high - h,
                    _ => 0.0,
                };
                self.put(items[nth], if down { (across, from) } else { (from, across) });
                from += if down { h } else { w } + gap;
            }
            let long = (from - gap).max(0.0);
            if down { (wide, long) } else { (long, high) }
        };
        self.resize(shape, all.0, all.1);
    }

    /// The shapes in one that aren't joints.
    fn items(&self, shape: usize) -> Vec<usize> {
        self.shapes[shape].kids.iter().copied().filter(|kid| self.shapes[*kid].way != Way::Joint).collect()
    }

    /// Where the line from above meets a group of boxes: between its two columns, or midway between the
    /// first and the last box's middle.
    fn stem(&self, group: usize) -> (f64, f64) {
        let items = self.items(group);
        if self.shapes[group].params.contains_key("secLinDir") {
            let left = items.iter().step_by(2).map(|item| self.shapes[*item].size().0).fold(0.0, f64::max);
            return (left + self.shapes[group].known.get("sibSp").copied().unwrap_or(0.0) / 2.0, 0.0);
        }
        let middles: Vec<(f64, f64)> = items.iter().map(|item| self.box_middle(*item)).collect();
        match (middles.first(), middles.last()) {
            (Some(first), Some(last)) => ((first.0 + last.0) / 2.0, (first.1 + last.1) / 2.0),
            _ => (0.0, 0.0),
        }
    }

    /// A point's own box with those under it.
    pub(super) fn box_and_under(&mut self, shape: usize) -> bool {
        let Some(own) = self.own_box(shape) else { return false };
        let (w, h) = self.shapes[own].size();
        let align = self.param(shape, "hierAlign");
        let side = match align.as_bytes().first() {
            Some(b'l') => Side::Right,
            Some(b'r') => Side::Left,
            Some(b'b') => Side::Above,
            _ => Side::Below,
        };
        let known = |what: &str| self.shapes[shape].known.get(what).copied().unwrap_or(0.0);
        let (gap, off) = (known("sp"), known("alignOff"));
        let upright = matches!(side, Side::Below | Side::Above);
        let mut from = if upright { h } else { w } + gap;
        let mut groups: Vec<usize> =
            self.items(shape).into_iter().filter(|kid| *kid != own && !self.items(*kid).is_empty()).collect();
        // Those who help somebody stand before those under him.
        let helps = |group: &usize| {
            let first = self.shapes[*group].kids.iter().find(|kid| self.shapes[**kid].way != Way::Joint);
            first.is_some_and(|kid| self.points.all[self.shapes[*kid].stands_for].kind == Kind::Assistant)
        };
        groups.sort_by_key(|group| !helps(group));
        self.put(own, (0.0, 0.0));
        let mut placed = vec![own];
        for group in groups {
            let (wide, high) = self.shapes[group].size();
            let stem = self.stem(group);
            let hangs =
                matches!(align, "tL" | "tR" | "bL" | "bR") && !self.shapes[group].params.contains_key("secLinDir");
            let across = match (upright, hangs) {
                (true, true) if align.ends_with('L') => w * off,
                (true, true) => w - w * off - wide,
                (true, false) => w / 2.0 - stem.0,
                _ if align.ends_with('T') => 0.0,
                _ if align.ends_with('B') => h - high,
                _ => h / 2.0 - stem.1,
            };
            self.put(
                group,
                match side {
                    Side::Below => (across, from),
                    Side::Above => (across, h - from - high),
                    Side::Right => (from, across),
                    Side::Left => (w - from - wide, across),
                },
            );
            from += if upright { high } else { wide } + gap;
            placed.push(group);
        }
        // All of it starts at the corner.
        let edge = |of: &dyn Fn(&Shape) -> f64, pick: fn(f64, f64) -> f64| {
            placed.iter().map(|at| of(&self.shapes[*at])).reduce(pick).unwrap_or(0.0)
        };
        let (left, top) = (edge(&|s| s.x, f64::min), edge(&|s| s.y, f64::min));
        let (right, bottom) = (edge(&|s| s.x + s.size().0, f64::max), edge(&|s| s.y + s.size().1, f64::max));
        for at in placed {
            let its = &mut self.shapes[at];
            (its.x, its.y) = (its.x - left, its.y - top);
        }
        self.resize(shape, right - left, bottom - top);
        true
    }

    /// Makes a whole tree as large as its frame lets it be, in its middle.
    pub(super) fn fit_tree(&mut self, shape: usize, (wide, high): (f64, f64)) -> bool {
        let (w, h) = self.shapes[shape].size();
        if w <= 0.0 || h <= 0.0 {
            return false;
        }
        let part = (wide / w).min(high / h);
        for at in self.all_in(shape) {
            let its = &mut self.shapes[at];
            (its.x, its.y) = (its.x * part, its.y * part);
            let lengths = its.known.iter_mut().filter(|(what, _)| !what.ends_with("FontSz") && !what.ends_with("Marg"));
            lengths.filter(|(what, _)| **what != "alignOff").for_each(|(_, value)| *value *= part);
        }
        let (more_x, more_y) = ((wide - w * part) / 2.0, (high - h * part) / 2.0);
        for kid in self.shapes[shape].kids.clone() {
            let its = &mut self.shapes[kid];
            (its.x, its.y) = (its.x + more_x, its.y + more_y);
        }
        self.resize(shape, wide, high);
        true
    }

    /// Draws the lines of the tree, now that all boxes have their places in the frame.
    pub(super) fn draw_lines(&mut self) {
        for group in 0..self.shapes.len() {
            if self.shapes[group].way != Way::Under {
                continue;
            }
            let above = (0..group).rev().find(|at| self.shapes[*at].kids.contains(&group));
            let kids = self.shapes[group].kids.clone();
            for (nth, joint) in kids.iter().copied().enumerate() {
                if self.shapes[joint].way != Way::Joint {
                    continue;
                }
                let to = kids[nth..].iter().copied().find(|kid| self.shapes[*kid].way != Way::Joint);
                let (Some(above), Some(to)) = (above, to) else { continue };
                let ends = [("srcNode", above), ("dstNode", to)].map(|(which, root)| {
                    let own = self.own_box(root)?;
                    let named = self.param(joint, which);
                    let inner = self.all_in(own).into_iter().find(|at| self.shapes[*at].name == named).unwrap_or(own);
                    let (w, h) = self.shapes[inner].size();
                    Some([self.shapes[inner].x, self.shapes[inner].y, w, h])
                });
                if let [Some(from), Some(to)] = ends {
                    self.shapes[joint].line = self.line_between(joint, from, to);
                }
            }
        }
    }

    fn line_between(&self, joint: usize, from: [f64; 4], to: [f64; 4]) -> Vec<(f64, f64)> {
        let middle = |[x, y, w, h]: [f64; 4]| (x + w / 2.0, y + h / 2.0);
        // The point of a box a line may start or end at that is nearest to the other box.
        let end = |which: &str, of: [f64; 4], other: (f64, f64)| {
            let [x, y, w, h] = of;
            let (across, down) = middle(of);
            let named = |name: &str| match name {
                "bCtr" => Some((across, y + h, true)),
                "tCtr" => Some((across, y, true)),
                "midL" => Some((x, down, false)),
                "midR" => Some((x + w, down, false)),
                _ => None,
            };
            let far = |(x, y, _): &(f64, f64, bool)| (x - other.0).hypot(y - other.1);
            let given = self.param(joint, which).split_whitespace().filter_map(named);
            given.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(if other.1 > y + h {
                (across, y + h, true)
            } else if other.1 < y {
                (across, y, true)
            } else {
                (if other.0 > across { x + w } else { x }, down, false)
            })
        };
        let begin = end("begPts", from, middle(to));
        let stop = end("endPts", to, (begin.0, begin.1));
        let (a, b) = ((begin.0, begin.1), (stop.0, stop.1));
        if self.param(joint, "connRout") != "bend" {
            return vec![a, b];
        }
        let bend = self.shapes[joint].known.get("bendDist").copied().filter(|_| self.param(joint, "bendPt") == "end");
        match (begin.2, stop.2) {
            (true, true) => {
                let at = bend.map_or((a.1 + b.1) / 2.0, |bend| if b.1 > a.1 { b.1 - bend } else { b.1 + bend });
                vec![a, (a.0, at), (b.0, at), b]
            }
            (false, false) => {
                let at = bend.map_or((a.0 + b.0) / 2.0, |bend| if b.0 > a.0 { b.0 - bend } else { b.0 + bend });
                vec![a, (at, a.1), (at, b.1), b]
            }
            (true, false) => vec![a, (a.0, b.1), b],
            (false, true) => vec![a, (b.0, a.1), b],
        }
    }
}
