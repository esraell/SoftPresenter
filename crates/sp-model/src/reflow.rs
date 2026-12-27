//! A song's words edited as text (Edit Words, `song words`, `song text`), put back in the song.
//!
//! The text holds a slide's words and nothing else, so each slide of the text is first paired with
//! the slide of the song whose words it has. That slide goes in with all it had: its id, look,
//! pictures, notes, actions, macros, timing and hot key. In this order:
//!
//! 1. The same words, in the same order (the longest order the two have in common).
//! 2. The same words anywhere: a verse moved.
//! 3. A slide's words parted over several slides, or several slides' words put on one. Parted, the
//!    first is the slide, and each after it is a copy that looks the same but does nothing of its
//!    own when it goes on screen. Put together, it is the first of them, and does what each did;
//!    what the others had that one slide can't have twice goes, and is said ([`LeftOut`]).
//! 4. Words that are alike: a verse corrected, or given a translation.
//! 5. The place: other words between the same two slides.
//!
//! A slide of the text left after that is a new one. A slide of the song left after that goes,
//! unless it has no words the text could show (a picture, a video, a page of an imported deck):
//! nobody took it out, so it stays, between the slides it was between.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::ops::Range;

use uuid::Uuid;

use crate::types::{Group, Object, ObjectKind, Presentation, Role, Slide};
use crate::{ShowAction, clean_box_text};

/// The most pairs of slides looked at one by one: 2,000 slides against 2,000. A longer text has its
/// slides paired by the words they share exactly, and by place.
const MOST_PAIRS: usize = 4_000_000;

/// How much alike two slides' words are to be the same slide, out of 1,000: half of their words.
const ALIKE: usize = 500;

/// What a slide had of its own that went when its words were put on the slide before it, which has
/// its own or can't have this one's: for telling whoever changed the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LeftOut {
    /// A picture or video, on the slide or behind it.
    Picture,
    /// Text boxes, shapes, web pages and the like, besides its words.
    Boxes,
    /// Its template, or how its words' box looked.
    Look,
    Transition,
    /// Going on by itself after a time.
    Timing,
    Label,
    HotKey,
}

/// A slide's words as the text shows them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Words {
    main: String,
    translation: String,
}

impl Words {
    fn of(slide: &Slide) -> Words {
        let of = |role: Role| slide.text_for(&role).map(clean_box_text).unwrap_or_default();
        Words { main: of(Role::primary()), translation: of(Role::translation()) }
    }

    fn is_empty(&self) -> bool {
        self.main.is_empty() && self.translation.is_empty()
    }
}

/// The slides of the song whose words a slide of the text has: one, or several put together.
#[derive(Clone, Debug, PartialEq)]
struct Source {
    old: Range<usize>,
    /// The slide's words were parted, and this is not the first part of them.
    later_part: bool,
}

/// Which slide of the text has the words of which slide of the song.
struct Pairs {
    /// For each slide of the text, where its words are from; `None` for a new slide.
    from: Vec<Option<Source>>,
    /// For each slide of the song, the first and last slide of the text with its words; `None` for
    /// one the text has no more.
    to: Vec<Option<(usize, usize)>>,
}

impl Pairs {
    fn put(&mut self, old: Range<usize>, new: usize) {
        self.to[old.clone()].fill(Some((new, new)));
        self.from[new] = Some(Source { old, later_part: false });
    }

    fn free_old(&self) -> Vec<usize> {
        (0..self.to.len()).filter(|at| self.to[*at].is_none()).collect()
    }

    fn free_new(&self) -> Vec<usize> {
        (0..self.from.len()).filter(|at| self.from[*at].is_none()).collect()
    }

    fn of(old: &[Words], new: &[Words]) -> Pairs {
        let mut pairs = Pairs { from: vec![None; new.len()], to: vec![None; old.len()] };
        let mut numbers: HashMap<&Words, usize> = HashMap::new();
        let mut number = |words| {
            let next = numbers.len();
            *numbers.entry(words).or_insert(next)
        };
        let old_numbers: Vec<usize> = old.iter().map(&mut number).collect();
        let new_numbers: Vec<usize> = new.iter().map(&mut number).collect();
        for (was, now) in in_order(&old_numbers, &new_numbers) {
            pairs.put(was..was + 1, now);
        }
        let gaps = (gaps(&pairs.to), gaps(&pairs.from));
        pairs.moved(&old_numbers, &new_numbers);
        if pairs.free_old().len().saturating_mul(pairs.free_new().len()) <= MOST_PAIRS {
            pairs.parted(old, new);
            pairs.put_together(old, new);
            pairs.alike(old, new, &gaps);
        }
        pairs.by_place();
        pairs
    }

    fn moved(&mut self, old: &[usize], new: &[usize]) {
        let mut left: HashMap<usize, VecDeque<usize>> = HashMap::new();
        for at in self.free_old() {
            left.entry(old[at]).or_default().push_back(at);
        }
        for at in self.free_new() {
            if let Some(was) = left.get_mut(&new[at]).and_then(VecDeque::pop_front) {
                self.put(was..was + 1, at);
            }
        }
    }

    fn parted(&mut self, old: &[Words], new: &[Words]) {
        for was in self.free_old() {
            let parts = self.free_new().into_iter().find_map(|first| {
                let free = (first..new.len()).take_while(|at| self.from[*at].is_none());
                pieces(&old[was], free.map(|at| &new[at])).map(|count| first..first + count)
            });
            let Some(parts) = parts else { continue };
            self.to[was] = Some((parts.start, parts.end - 1));
            for at in parts.clone() {
                self.from[at] = Some(Source { old: was..was + 1, later_part: at > parts.start });
            }
        }
    }

    fn put_together(&mut self, old: &[Words], new: &[Words]) {
        for now in self.free_new() {
            let parts = self.free_old().into_iter().find_map(|first| {
                let free = (first..old.len()).take_while(|at| self.to[*at].is_none());
                pieces(&new[now], free.map(|at| &old[at])).map(|count| first..first + count)
            });
            if let Some(parts) = parts {
                self.put(parts, now);
            }
        }
    }

    /// The most alike first; of those as much alike, one between the same two unchanged slides
    /// first, then in the songs' order (so each of a chorus's copies stays the copy it was).
    fn alike(&mut self, old: &[Words], new: &[Words], (old_gaps, new_gaps): &(Vec<usize>, Vec<usize>)) {
        let mut numbers: HashMap<String, usize> = HashMap::new();
        let mut each = |words: &Words| {
            let words = [&words.main, &words.translation].map(|text| text.to_lowercase());
            let split = words.iter().flat_map(|text| text.split(|c: char| !c.is_alphanumeric()));
            let mut found: Vec<usize> = split
                .filter(|word| !word.is_empty())
                .map(|word| {
                    let next = numbers.len();
                    *numbers.entry(word.to_owned()).or_insert(next)
                })
                .collect();
            found.sort_unstable();
            found
        };
        let free_old: Vec<(usize, Vec<usize>)> = self.free_old().iter().map(|at| (*at, each(&old[*at]))).collect();
        let free_new: Vec<(usize, Vec<usize>)> = self.free_new().iter().map(|at| (*at, each(&new[*at]))).collect();
        let mut found = Vec::new();
        for (was, was_words) in &free_old {
            for (now, now_words) in &free_new {
                let same = |of: fn(&Words) -> &String| !of(&old[*was]).is_empty() && of(&old[*was]) == of(&new[*now]);
                // The one language as it was, and the other added, changed or taken away.
                let much = if same(|words| &words.main) || same(|words| &words.translation) {
                    1000
                } else {
                    likeness(was_words, now_words)
                };
                if much >= ALIKE {
                    found.push((Reverse(much), old_gaps[*was] != new_gaps[*now], *was, *now));
                }
            }
        }
        found.sort_unstable();
        for (_, _, was, now) in found {
            if self.to[was].is_none() && self.from[now].is_none() {
                self.put(was..was + 1, now);
            }
        }
    }

    /// A slide of the text has the place of the slide of the song next to the one its neighbour
    /// has, if no other has that: by its neighbour before it, then by the one after.
    fn by_place(&mut self) {
        let mut next = Some(0);
        for now in 0..self.from.len() {
            if self.from[now].is_none()
                && let Some(was) = next.filter(|was| self.to.get(*was).is_some_and(Option::is_none))
            {
                self.put(was..was + 1, now);
            }
            next = self.from[now].as_ref().map_or(next, |source| Some(source.old.end));
        }
        let mut before = self.to.len().checked_sub(1);
        for now in (0..self.from.len()).rev() {
            if self.from[now].is_none()
                && let Some(was) = before.filter(|was| self.to[*was].is_none())
            {
                self.put(was..was + 1, now);
            }
            before = self.from[now].as_ref().map_or(before, |source| source.old.start.checked_sub(1));
        }
    }
}

/// For each place, how many before it are paired: two free places with the same number are between
/// the same pairs.
fn gaps<T>(paired: &[Option<T>]) -> Vec<usize> {
    let mut count = 0;
    let before = |one: &Option<T>| {
        let before = count;
        count += usize::from(one.is_some());
        before
    };
    paired.iter().map(before).collect()
}

/// The places of what `old` and `new` have in common in the same order, as long as can be.
fn in_order(old: &[usize], new: &[usize]) -> Vec<(usize, usize)> {
    let start = old.iter().zip(new).take_while(|(was, now)| was == now).count();
    let (old_left, new_left) = (&old[start..], &new[start..]);
    let end = old_left.iter().rev().zip(new_left.iter().rev()).take_while(|(was, now)| was == now).count();
    let (olds, news) = (&old_left[..old_left.len() - end], &new_left[..new_left.len() - end]);
    let mut pairs: Vec<(usize, usize)> = (0..start).map(|at| (at, at)).collect();
    if olds.len().saturating_mul(news.len()) <= MOST_PAIRS {
        // The longest from each pair of places on.
        let wide = news.len() + 1;
        let mut longest = vec![0_u32; (olds.len() + 1) * wide];
        for was in (0..olds.len()).rev() {
            for now in (0..news.len()).rev() {
                longest[was * wide + now] = if olds[was] == news[now] {
                    longest[(was + 1) * wide + now + 1] + 1
                } else {
                    longest[(was + 1) * wide + now].max(longest[was * wide + now + 1])
                };
            }
        }
        let (mut was, mut now) = (0, 0);
        while was < olds.len() && now < news.len() {
            if olds[was] == news[now] {
                pairs.push((start + was, start + now));
                (was, now) = (was + 1, now + 1);
            } else if longest[(was + 1) * wide + now] >= longest[was * wide + now + 1] {
                was += 1;
            } else {
                now += 1;
            }
        }
    }
    pairs.extend((0..end).rev().map(|back| (old.len() - 1 - back, new.len() - 1 - back)));
    pairs
}

/// How many of `parts`, from the first, one after another make just the words of `whole`.
fn pieces<'a>(whole: &Words, parts: impl Iterator<Item = &'a Words>) -> Option<usize> {
    fn after<'t>(text: &'t str, first: &str) -> Option<&'t str> {
        let rest = text.strip_prefix(first)?;
        if rest.is_empty() || first.is_empty() { Some(rest) } else { rest.strip_prefix(['\n', ' ']) }
    }
    let (mut main, mut translation) = (whole.main.as_str(), whole.translation.as_str());
    for (at, part) in parts.enumerate() {
        main = after(main, &part.main)?;
        translation = after(translation, &part.translation)?;
        if main.is_empty() && translation.is_empty() {
            return Some(at + 1);
        }
    }
    None
}

/// How many of their words two slides share, out of 1,000. Each slide's words are numbers, in
/// order.
fn likeness(one: &[usize], other: &[usize]) -> usize {
    let all = one.len() + other.len();
    // So unlike in length that they can't be alike.
    if all == 0 || 2000 * one.len().min(other.len()) < ALIKE * all {
        return 0;
    }
    let (mut a, mut b, mut shared) = (0, 0, 0);
    while a < one.len() && b < other.len() {
        match one[a].cmp(&other[b]) {
            std::cmp::Ordering::Less => a += 1,
            std::cmp::Ordering::Greater => b += 1,
            std::cmp::Ordering::Equal => (a, b, shared) = (a + 1, b + 1, shared + 1),
        }
    }
    2000 * shared / all
}

/// A slide of the song's: the place of its group, and the first and last slide of the text with its
/// words.
type Kept = (usize, Option<(usize, usize)>);

/// For each slide of the song, where the nearest one before it (`before`, else after it) whose words
/// the text has went; `within`: only one of its own group.
fn nearest(slides: &[Kept], before: bool, within: bool) -> Vec<Option<(usize, usize)>> {
    let mut found = vec![None; slides.len()];
    let mut last: Option<(usize, (usize, usize))> = None;
    let look = |at: usize| {
        let (group, place) = slides[at];
        found[at] = last.filter(|(near, _)| !within || *near == group).map(|(_, place)| place);
        last = place.map(|place| (group, place)).or(last);
    };
    if before {
        (0..slides.len()).for_each(look)
    } else {
        (0..slides.len()).rev().for_each(look)
    }
    found
}

impl Slide {
    /// The rest of a slide whose words were parted: it looks the same and is timed the same, with
    /// ids of its own. What the slide does when it goes on screen, its hot key, its label and its
    /// notes stay with the first part, so nothing is done twice.
    fn later_part(&self) -> Slide {
        let mut part = Slide {
            id: Uuid::new_v4(),
            label: None,
            notes: None,
            actions: Vec::new(),
            macros: Vec::new(),
            hot_key: None,
            check: None,
            ..self.clone()
        };
        for object in &mut part.objects {
            object.id = Uuid::new_v4();
        }
        part
    }

    /// Takes on what another slide has, whose words are now on this one: its notes, its hot key if
    /// this one has none, its macros, and its actions but for a second picture behind the words. The
    /// slide is on if either was. What the other had besides goes, and is put in `left_out`.
    fn take_on(&mut self, other: &Slide, left_out: &mut BTreeSet<LeftOut>) {
        left_out.extend(self.gone_from(other));
        self.enabled |= other.enabled;
        self.notes = match (self.notes.take(), &other.notes) {
            (Some(mine), Some(theirs)) if mine != *theirs => Some(format!("{mine}\n{theirs}")),
            (mine, theirs) => mine.or_else(|| theirs.clone()),
        };
        self.hot_key = self.hot_key.or(other.hot_key);
        self.check = self.check.take().or_else(|| other.check.clone());
        let media = |action: &ShowAction| matches!(action, ShowAction::Media { .. });
        for action in &other.actions {
            let second = media(action) && self.actions.iter().any(media);
            if !second && !self.actions.contains(action) {
                self.actions.push(action.clone());
            }
        }
        for id in &other.macros {
            self.add_macro(*id);
        }
    }

    /// What of its own `other` loses as this slide takes it on (`take_on`, before it has).
    fn gone_from(&self, other: &Slide) -> Vec<LeftOut> {
        fn own<T: PartialEq>(theirs: &Option<T>, mine: &Option<T>) -> bool {
            theirs.is_some() && theirs != mine
        }
        let mut gone = Vec::new();
        let words = [Role::primary(), Role::translation()];
        let box_of = |slide: &Slide, role: &Role| {
            slide.objects.iter().position(|object| object.role.as_ref() == Some(role) && object.as_text().is_some())
        };
        let boxes = words.clone().map(|role| box_of(other, &role));
        for (_, theirs) in other.objects.iter().enumerate().filter(|(at, _)| !boxes.contains(&Some(*at))) {
            let alike = |mine: &Object| *mine == Object { id: mine.id, name: mine.name.clone(), ..theirs.clone() };
            if !self.objects.iter().any(alike) {
                let picture = matches!(theirs.kind, ObjectKind::Image { .. });
                gone.push(if picture { LeftOut::Picture } else { LeftOut::Boxes });
            }
        }
        for (role, at) in words.into_iter().zip(boxes) {
            let Some(theirs) = at.map(|at| &other.objects[at]) else { continue };
            let plain = Object::text(role.clone(), String::new());
            let mine = box_of(self, &role).map_or(&plain, |at| &self.objects[at]);
            if theirs.as_text().is_some_and(|words| !words.is_empty()) && !theirs.looks_as(mine) {
                gone.push(LeftOut::Look);
            }
        }
        let media = |action: &&ShowAction| matches!(action, ShowAction::Media { .. });
        if self.actions.iter().any(|action| media(&action))
            && other.actions.iter().filter(media).any(|action| !self.actions.contains(action))
        {
            gone.push(LeftOut::Picture);
        }
        let rest = [
            (own(&other.template, &self.template), LeftOut::Look),
            (own(&other.transition, &self.transition), LeftOut::Transition),
            (own(&other.advance, &self.advance), LeftOut::Timing),
            (own(&other.label, &self.label), LeftOut::Label),
            (self.hot_key.is_some() && own(&other.hot_key, &self.hot_key), LeftOut::HotKey),
        ];
        gone.extend(rest.into_iter().filter(|(own, _)| *own).map(|(_, what)| what));
        gone
    }
}

impl Object {
    /// Whether a text box looks as another does, whatever words the two have. Words that look
    /// different from the rest of their box are a look of its own, but for one look all over.
    fn looks_as(&self, other: &Object) -> bool {
        // The box with no words, and the look all its words have over the box's.
        let bare = |object: &Object| {
            let mut bare = Object { id: other.id, name: String::new(), ..object.clone() };
            let ObjectKind::Text { text, spans, paragraphs, .. } = &mut bare.kind else { return None };
            if !paragraphs.is_empty() {
                return None;
            }
            let over = match spans.as_slice() {
                [] => None,
                [all] if all.start == 0 && all.end >= text.chars().count() => Some(all.style.clone()),
                _ => return None,
            };
            text.clear();
            spans.clear();
            Some((bare, over))
        };
        let mine = bare(self);
        mine.is_some() && mine == bare(other)
    }
}

impl Presentation {
    /// The song with the words of `text` (the song text format: `[Group]` lines, a blank line
    /// between slides, `--` before a translation), as Edit Words makes it. A slide stays the slide
    /// it was, with all it had, wherever its words are in the text, and a slide the text shows no
    /// words of stays between its neighbours: the module's notes say how. A group named as before
    /// keeps its id and colour. The automatic arrangement follows the new groups (see
    /// [`Presentation::follow_parts_as_text`] for the one a song edited as text is given).
    pub fn reflowed(&self, text: &str) -> Presentation {
        self.reflowed_saying(text).0
    }

    /// The same, with what went of slides whose words were put on the slide before them.
    pub fn reflowed_saying(&self, text: &str) -> (Presentation, BTreeSet<LeftOut>) {
        let mut left_out = BTreeSet::new();
        let mut groups = crate::parse_song_text(&self.title, text).groups;
        let slides: Vec<(usize, &Slide)> =
            self.groups.iter().enumerate().flat_map(|(at, group)| group.slides.iter().map(move |s| (at, s))).collect();
        // The slides the text shows words of, by their places in `slides`, and those words.
        let (shown, words): (Vec<usize>, Vec<Words>) = slides
            .iter()
            .enumerate()
            .map(|(at, (_, slide))| (at, Words::of(slide)))
            .filter(|(_, words)| !words.is_empty())
            .unzip();
        let typed: Vec<Words> = groups.iter().flat_map(|group| &group.slides).map(Words::of).collect();
        let pairs = Pairs::of(&words, &typed);

        for (now, slide) in groups.iter_mut().flat_map(|group| &mut group.slides).enumerate() {
            let Some(Source { old, later_part }) = &pairs.from[now] else { continue };
            let was = slides[shown[old.start]].1;
            let mut kept = if *later_part { was.later_part() } else { was.clone() };
            if words[old.start] != typed[now] {
                kept.set_words(&typed[now].main, &typed[now].translation);
            }
            for other in &shown[old.start + 1..old.end] {
                kept.take_on(slides[*other].1, &mut left_out);
            }
            *slide = kept;
        }
        let ids = self.name_groups(&mut groups, |now| {
            let source = pairs.from[now].as_ref()?;
            Some(slides[shown[source.old.start]].0)
        });
        let mut places: Vec<Kept> = slides.iter().map(|(group, _)| (*group, None)).collect();
        for (at, to) in shown.iter().zip(&pairs.to) {
            places[*at].1 = *to;
        }
        let has_words: HashSet<usize> = shown.into_iter().collect();
        let groups = self.with_wordless(groups, &slides, &places, &has_words, &ids);
        let mut rebuilt = Presentation {
            id: self.id,
            title: self.title.clone(),
            groups,
            copyright: self.copyright.clone(),
            theme: self.theme,
            arrangements: self.arrangements.clone(),
            arrangement: self.arrangement,
            loops: self.loops,
            transition: self.transition,
            catalog: self.catalog.clone(),
        };
        rebuilt.follow_parts_from(self);
        (rebuilt, left_out)
    }

    /// Gives each group of the text the id of a group of the song with its name, so arrangements
    /// keep their groups when one is added, removed or moved: one it has a slide of (`group_of`
    /// says which group a slide of the text is from), else the first no other has. Returns, for each
    /// group of the song, the group of the text that has its id.
    fn name_groups(&self, groups: &mut [Group], group_of: impl Fn(usize) -> Option<usize>) -> Vec<Option<usize>> {
        let mut taken: Vec<Option<usize>> = vec![None; self.groups.len()];
        let mut named = vec![false; groups.len()];
        let mut first = 0;
        for (now, group) in groups.iter_mut().enumerate() {
            if let Some(same) = self.groups.iter().find(|was| was.name == group.name) {
                group.color = same.color;
            }
            let mut from = (first..first + group.slides.len()).filter_map(&group_of);
            first += group.slides.len();
            if let Some(was) = from.find(|was| taken[*was].is_none() && self.groups[*was].name == group.name) {
                (taken[was], named[now]) = (Some(now), true);
            }
        }
        for (now, group) in groups.iter().enumerate().filter(|(now, _)| !named[*now]) {
            if let Some(was) =
                (0..taken.len()).find(|was| taken[*was].is_none() && self.groups[*was].name == group.name)
            {
                taken[was] = Some(now);
            }
        }
        for (was, now) in taken.iter().enumerate() {
            if let Some(now) = now {
                (groups[*now].id, groups[*now].color) = (self.groups[was].id, self.groups[was].color);
            }
        }
        taken
    }

    /// Puts the song's slides the text has no words of back among `groups`: after the slide of
    /// their group that was before them, or before the one that was after them. With no slide of
    /// their group left in the text, they are in the group that has its id now (`ids`), or else
    /// their own group stays, after the group that was before it.
    fn with_wordless(
        &self,
        groups: Vec<Group>,
        slides: &[(usize, &Slide)],
        places: &[Kept],
        has_words: &HashSet<usize>,
        ids: &[Option<usize>],
    ) -> Vec<Group> {
        // Which group of the text each of its slides is in.
        let group_at: Vec<usize> =
            groups.iter().enumerate().flat_map(|(at, group)| std::iter::repeat_n(at, group.slides.len())).collect();
        let [mut before, mut after] = [(); 2].map(|()| vec![Vec::new(); group_at.len()]);
        let mut first: Vec<Vec<Slide>> = vec![Vec::new(); groups.len()];
        // Groups of their own, by the group of the text they go before: past the last, at the end.
        let mut own: Vec<Vec<Group>> = vec![Vec::new(); groups.len() + 1];
        let mut made: Option<(usize, usize)> = None;
        let (near_before, near_after) = (nearest(places, true, true), nearest(places, false, true));
        let (any_before, any_after) = (nearest(places, true, false), nearest(places, false, false));
        for (at, (group, slide)) in slides.iter().enumerate().filter(|(at, _)| !has_words.contains(at)) {
            let slide = (*slide).clone();
            if let Some((_, last)) = near_before[at] {
                after[last].push(slide);
            } else if let Some((next, _)) = near_after[at] {
                before[next].push(slide);
            } else if let Some(now) = ids[*group] {
                first[now].push(slide);
            } else {
                let slot = match (made, any_before[at], any_after[at]) {
                    (Some((last, slot)), _, _) if last == *group => slot,
                    (_, Some((_, last)), _) => group_at[last] + 1,
                    (_, None, Some((next, _))) => group_at[next],
                    (_, None, None) => 0,
                };
                if made.is_none_or(|(last, _)| last != *group) {
                    own[slot].push(Group { slides: Vec::new(), ..self.groups[*group].clone() });
                    made = Some((*group, slot));
                }
                if let Some(kept) = own[slot].last_mut() {
                    kept.slides.push(slide);
                }
            }
        }
        let mut rebuilt = Vec::with_capacity(groups.len());
        let mut around = before.into_iter().zip(after);
        let mut own = own.into_iter();
        for (mut group, first) in groups.into_iter().zip(first) {
            rebuilt.extend(own.next().unwrap_or_default());
            let mut whole = first;
            for slide in std::mem::take(&mut group.slides) {
                let (before, after) = around.next().unwrap_or_default();
                whole.extend(before);
                whole.push(slide);
                whole.extend(after);
            }
            group.slides = whole;
            rebuilt.push(group);
        }
        rebuilt.extend(own.flatten());
        rebuilt
    }
}

#[cfg(test)]
mod tests;
