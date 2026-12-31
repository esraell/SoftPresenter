//! The pictures of slides that pages ask for: one record for each slide (in each version, and at each click),
//! whatever number of pages ask for it. The requests join at the record, so one drawing answers them all, and the app takes from
//! here what it is to draw next (`App::tick_page_pictures`): nobody else keeps a list.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use sp_model::Uuid;
use sp_render::PaintError;
use tokio::sync::oneshot;

use super::{Rgba, Shared, read_as_jpeg};
use crate::thumbs::small::{Small, Try, Why};

/// How long a request waits for its picture; past that the page asks again.
pub const ANSWER_WITHIN: Duration = Duration::from_secs(5);
/// How long the graphics have to finish one picture. Graphics that work in software take seconds for each.
pub const PICTURE_WITHIN: Duration = Duration::from_secs(30);
/// How long a picture is still drawn after the last request for it: longer than a page waits before it asks
/// again (`remote.js`), and what comes meanwhile is there for it.
const STILL_WANTED: Duration = Duration::from_secs(20);
/// The most pictures being drawn at once, counted until each has been read back.
const MOST_DRAWING: usize = 2;
/// The most pictures still to come; past that a page is told that the app is busy.
const MOST_OWED: usize = 64;
/// The bytes of pictures kept, and the most of them whatever their size.
pub const THUMB_CACHE_BYTES: usize = 24 * 1024 * 1024;
const MOST_KEPT: usize = 4096;
/// When a page that is told "not now" may ask again, where nothing says better.
pub const ASK_AGAIN: Duration = Duration::from_secs(2);

/// A slide (or an item of the media bin), the version it is drawn in (`None` as usual), and the click it is
/// drawn as it is after (`None`: whole). Pages at different clicks each have a picture of their own.
pub type Key = (Uuid, Option<Uuid>, Option<u16>);

/// The click an address asks a slide at: the four digits after those of its look, 16 ([`Key`]).
pub fn step_asked(look: &str) -> Option<u16> {
    u16::from_str_radix(look.get(16..).filter(|step| step.len() == 4)?, 16).ok()
}

/// What a request is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Here(Bytes),
    /// It looks different now: its current look, for the address to go to instead.
    Moved(String),
    /// There is no such slide.
    Missing,
    /// It can't be drawn as it is.
    TooHeavy,
    /// Not now: to be asked for again after this long.
    NotNow(Duration),
}

pub enum Asked {
    Said(Said),
    /// The app has been given it to do.
    Later(oneshot::Receiver<Said>),
}

struct Kept {
    /// (Its look is one the app has said is the slide's.)
    small: Small<(), String, Bytes>,
    /// The requests waiting, each with the look it asked for.
    waiting: Vec<(String, oneshot::Sender<Said>)>,
    asked: Instant,
    /// When it was last asked for, to let go of the one that wasn't for longest.
    used: u64,
    /// Its place among those to be drawn: the lowest is next.
    turn: u64,
    /// Being drawn or read back, in this look.
    in_hand: Option<String>,
}

impl Kept {
    /// A request asks for another look than the app has said it has.
    fn unchecked(&self) -> bool {
        self.waiting.iter().any(|(look, _)| self.small.look() != Some(look))
    }

    /// Answers the requests for the look it has. (One for another look waits until the app has said which it is:
    /// a browser keeps what it is sent under that address for good.)
    fn say(&mut self, said: &Said) {
        let look = self.small.look();
        for (_, request) in self.waiting.extract_if(.., |(asked, _)| look == Some(asked)) {
            let _ = request.send(said.clone());
        }
    }

    /// What can be said at once of the look it has.
    fn said(&self, now: Instant) -> Option<Said> {
        if let Some(jpeg) = self.small.look().and_then(|look| self.small.there_as(look)) {
            return Some(Said::Here(jpeg.clone()));
        }
        match self.small.why()? {
            Why::Cannot { again: None } => Some(Said::TooHeavy),
            Why::Cannot { again: Some(again) } if again > now => Some(Said::NotNow(again - now)),
            _ => None,
        }
    }

    /// Nobody will miss it: no picture there, none to come, and nothing known of why.
    fn empty(&self) -> bool {
        self.waiting.is_empty()
            && self.in_hand.is_none()
            && !self.small.is_wanted()
            && !self.small.is_there()
            && !matches!(self.small.why(), Some(Why::Cannot { .. }))
    }
}

#[derive(Default)]
struct Map {
    kept: HashMap<Key, Kept>,
    bytes: usize,
    tick: u64,
    drawing: usize,
    /// Somebody may want one: with nobody, the app's every pass needn't look through those kept.
    wanted: bool,
}

impl Map {
    fn next_tick(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }

    /// Requests that have gone are forgotten, and what nobody has asked for in a while isn't drawn.
    fn tidy(&mut self, now: Instant) {
        self.kept.retain(|_, kept| {
            kept.waiting.retain(|(_, request)| !request.is_closed());
            if kept.waiting.is_empty() && now.saturating_duration_since(kept.asked) >= STILL_WANTED {
                kept.small.unwanted();
            }
            !kept.empty()
        });
    }

    fn let_go_of_some(&mut self) {
        while self.bytes > THUMB_CACHE_BYTES || self.kept.len() > MOST_KEPT {
            let idle = self.kept.iter().filter(|(_, kept)| kept.waiting.is_empty() && kept.in_hand.is_none());
            let Some(oldest) = idle.min_by_key(|(_, kept)| kept.used).map(|(key, _)| *key) else { break };
            self.remove(&oldest);
        }
    }

    fn remove(&mut self, key: &Key) -> Option<Kept> {
        let mut gone = self.kept.remove(key)?;
        self.bytes -= gone.small.take().map_or(0, |jpeg| jpeg.len());
        Some(gone)
    }
}

type Read = Box<dyn FnOnce() -> Option<Rgba> + Send>;

#[derive(Default)]
pub struct Pictures {
    map: Mutex<Map>,
    /// To the thread that reads the pictures back: one of its own, as a read can take as long as the graphics
    /// do, and the server's others are for signing in.
    reader: Mutex<Option<mpsc::Sender<(InHand, Read)>>>,
}

impl Pictures {
    fn map(&self) -> MutexGuard<'_, Map> {
        self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A request for the picture `key` has in `look`.
    pub fn ask(&self, key: Key, look: &str, now: Instant) -> Asked {
        let mut map = self.map();
        let used = map.next_tick();
        map.wanted = true;
        let known = map.kept.get_mut(&key).and_then(|kept| {
            kept.used = used;
            if let Some(jpeg) = kept.small.there_as(look) {
                return Some(Said::Here(jpeg.clone()));
            }
            if kept.small.look().is_none_or(|known| known != look) {
                return None;
            }
            kept.asked = now;
            kept.small.want((), look.to_owned(), now);
            kept.said(now)
        });
        if let Some(said) = known {
            return Asked::Said(said);
        }
        if !map.kept.get(&key).is_some_and(|kept| kept.small.owed() || !kept.waiting.is_empty()) {
            map.tidy(now);
            let owed = map.kept.values().filter(|kept| kept.small.owed() || !kept.waiting.is_empty()).count();
            if owed >= MOST_OWED {
                return Asked::Said(Said::NotNow(ASK_AGAIN));
            }
        }
        let (request, answer) = oneshot::channel();
        let kept = map.kept.entry(key).or_insert_with(|| Kept {
            small: Small::new(),
            waiting: Vec::new(),
            asked: now,
            used,
            turn: used,
            in_hand: None,
        });
        kept.asked = now;
        kept.waiting.push((look.to_owned(), request));
        Asked::Later(answer)
    }

    /// A request has waited as long as one does; the page will ask again.
    pub fn waited(&self, key: Key, now: Instant) {
        if let Some(kept) = self.map().kept.get_mut(&key) {
            kept.asked = now;
        }
    }

    /// The next asked for in a look the app hasn't said it has.
    pub fn unchecked(&self, now: Instant) -> Option<Key> {
        let mut map = self.map();
        if !map.wanted {
            return None;
        }
        map.tidy(now);
        map.kept.iter().filter(|(_, kept)| kept.unchecked()).min_by_key(|(_, kept)| kept.turn).map(|(key, _)| *key)
    }

    /// The look `key` has now; `None` when there is no such slide.
    pub fn look_is(&self, key: Key, current: Option<String>, now: Instant) {
        let mut map = self.map();
        let Some(current) = current else {
            for (_, request) in map.remove(&key).into_iter().flat_map(|gone| gone.waiting) {
                let _ = request.send(Said::Missing);
            }
            return;
        };
        let Some(kept) = map.kept.get_mut(&key) else { return };
        let (here, moved) = std::mem::take(&mut kept.waiting).into_iter().partition(|(look, _)| *look == current);
        kept.waiting = here;
        for (_, request) in moved {
            let _ = request.send(Said::Moved(current.clone()));
        }
        if !kept.waiting.is_empty() {
            kept.small.want((), current, now);
            if let Some(said) = kept.said(now) {
                kept.say(&said);
            }
        } else if kept.small.look() != Some(&current) {
            // (Asked for in the look it has now, it is drawn.)
            kept.small.unwanted();
        }
    }

    /// The next to be drawn now, and in which look: first those a request waits for (a page that has gone on to
    /// the next click or slide has dropped its last), and of these those not tried yet. `None` too while as
    /// many are being drawn as may be.
    pub fn next(&self, now: Instant) -> Option<(Key, String)> {
        let mut map = self.map();
        if !map.wanted {
            return None;
        }
        map.tidy(now);
        if map.drawing >= MOST_DRAWING {
            return None;
        }
        let due = map.kept.iter().filter(|(_, kept)| kept.in_hand.is_none() && kept.small.due(now));
        let (key, kept) =
            due.min_by_key(|(_, kept)| (kept.waiting.is_empty(), kept.small.next_try() != Try::First, kept.turn))?;
        Some((*key, kept.small.look()?.clone()))
    }

    pub fn next_try(&self, key: Key) -> Try {
        self.map().kept.get(&key).map_or(Try::First, |kept| kept.small.next_try())
    }

    /// When to look again for something to do, if nothing happens before.
    pub fn next_at(&self, now: Instant) -> Option<Instant> {
        let mut map = self.map();
        if !map.wanted {
            return None;
        }
        map.tidy(now);
        map.wanted = map.kept.values().any(|kept| !kept.waiting.is_empty() || kept.small.is_wanted());
        if map.kept.values().any(Kept::unchecked) {
            return Some(now);
        }
        // (As one has been read back the app is woken: `InHand`.)
        let may = map.drawing < MOST_DRAWING;
        let waiting = map.kept.values().filter(|kept| may && kept.in_hand.is_none());
        waiting.filter_map(|kept| if kept.small.due(now) { Some(now) } else { kept.small.tried_again_at() }).min()
    }

    /// Its files are being read: it is drawn once they have been.
    pub fn reading(&self, key: Key, files: HashSet<String>) {
        self.tried(key, |small| small.reading(files, None));
    }

    /// It was tried and didn't come.
    pub fn not_come(&self, key: Key, why: &PaintError, now: Instant) {
        self.tried(key, |small| small.not_come(why, now));
        if let Some(kept) = self.map().kept.get_mut(&key)
            && let Some(said) = kept.said(now)
        {
            kept.say(&said);
        }
    }

    fn tried(&self, key: Key, what: impl FnOnce(&mut Small<(), String, Bytes>)) {
        let mut map = self.map();
        let turn = map.next_tick();
        if let Some(kept) = map.kept.get_mut(&key) {
            kept.turn = turn;
            what(&mut kept.small);
        }
    }

    pub fn file_read(&self, file: &str, now: Instant) {
        self.map().kept.values_mut().for_each(|kept| {
            kept.small.file_read(file, now);
        });
    }

    /// The graphics have been set up anew: what couldn't be drawn may be now.
    pub fn graphics_anew(&self, now: Instant) {
        self.map().kept.values_mut().for_each(|kept| kept.small.tried_anew(now));
    }

    /// The pictures kept are let go.
    pub fn forget(&self) {
        let mut map = self.map();
        map.bytes = 0;
        map.kept.values_mut().for_each(|kept| drop(kept.small.take()));
        map.kept.retain(|_, kept| !kept.empty());
    }

    fn in_hand(&self, key: Key, look: &str) {
        let mut map = self.map();
        map.drawing += 1;
        if let Some(kept) = map.kept.get_mut(&key) {
            kept.in_hand = Some(look.to_owned());
        }
    }

    /// It has been read back, or it couldn't be.
    fn read(&self, key: Key, look: &str, jpeg: Option<Bytes>, now: Instant) {
        let mut map = self.map();
        map.drawing -= 1;
        let turn = map.next_tick();
        let Some(kept) = map.kept.get_mut(&key) else { return };
        kept.in_hand = None;
        // (In another look by now, it is still to come.)
        if kept.small.look().is_none_or(|wanted| wanted != look) {
            return;
        }
        kept.turn = turn;
        let Some(jpeg) = jpeg else {
            kept.small.not_come(&PaintError::NotNow("it couldn't be read back".to_owned()), now);
            return;
        };
        let new = jpeg.len();
        let old = kept.small.came(jpeg, HashSet::new(), false).picture.map_or(0, |old| old.len());
        if let Some(said) = kept.said(now) {
            kept.say(&said);
        }
        map.bytes = map.bytes + new - old;
        map.let_go_of_some();
    }

    /// Has the thread of its own read it back, begun if it isn't there. (Where none can be, the picture didn't
    /// come: the job says so as it goes.)
    fn hand(&self, mut job: (InHand, Read)) {
        let mut reader = self.reader.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(to) = reader.as_ref() {
            match to.send(job) {
                Ok(()) => return,
                Err(mpsc::SendError(back)) => job = back,
            }
        }
        let (to, jobs) = mpsc::channel::<(InHand, Read)>();
        let begun = std::thread::Builder::new().name("page pictures".into()).spawn(move || {
            for (hand, read) in jobs {
                hand.read(read_as_jpeg(read, 82).map(Bytes::from));
            }
        });
        *reader = begun.is_ok().then(|| to.clone());
        drop(reader);
        let _ = to.send(job);
    }
}

/// A picture that was painted and is to be read back. However that ends, its record hears of it, and the app
/// that there is room for the next.
struct InHand {
    shared: Arc<Shared>,
    key: Key,
    look: String,
    jpeg: Option<Bytes>,
}

impl InHand {
    fn read(mut self, jpeg: Option<Bytes>) {
        self.jpeg = jpeg;
    }
}

impl Drop for InHand {
    fn drop(&mut self) {
        self.shared.pictures.read(self.key, &self.look, self.jpeg.take(), Instant::now());
        self.shared.backend.pictures_asked();
    }
}

impl Shared {
    /// The picture `key` has in `look` has been painted: `read` waits for the graphics to finish it.
    pub fn read_back(self: &Arc<Self>, key: Key, look: String, read: Read) {
        self.pictures.in_hand(key, &look);
        self.pictures.hand((InHand { shared: self.clone(), key, look, jpeg: None }, read));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLIDE: Key = (Uuid::from_u128(1), None, None);

    fn later(asked: Asked) -> oneshot::Receiver<Said> {
        match asked {
            Asked::Later(answer) => answer,
            Asked::Said(said) => panic!("said at once: {said:?}"),
        }
    }

    fn at_once(asked: Asked) -> Said {
        match asked {
            Asked::Said(said) => said,
            Asked::Later(_) => panic!("not said at once"),
        }
    }

    /// An old or made-up look has nothing drawn, and what is known of the slide stays known.
    #[test]
    fn another_look_is_sent_on_and_changes_nothing() {
        let (pictures, now) = (Pictures::default(), Instant::now());
        let mut first = later(pictures.ask(SLIDE, "a", now));
        assert!(pictures.next(now).is_none(), "not before the app has said that it has that look");
        assert_eq!(pictures.unchecked(now), Some(SLIDE));
        pictures.look_is(SLIDE, Some("a".to_owned()), now);
        assert_eq!(pictures.next(now), Some((SLIDE, "a".to_owned())));
        pictures.not_come(SLIDE, &PaintError::TooHeavy, now);
        assert_eq!(first.try_recv(), Ok(Said::TooHeavy));
        let mut made_up = later(pictures.ask(SLIDE, "f", now));
        pictures.look_is(SLIDE, pictures.unchecked(now).map(|_| "a".to_owned()), now);
        assert_eq!(made_up.try_recv(), Ok(Said::Moved("a".to_owned())));
        assert!(pictures.next(now).is_none() && pictures.next_at(now).is_none());
        assert_eq!(at_once(pictures.ask(SLIDE, "a", now)), Said::TooHeavy, "not tried again");
        // Another look: it is.
        let _changed = later(pictures.ask(SLIDE, "b", now));
        pictures.look_is(SLIDE, Some("b".to_owned()), now);
        assert_eq!(pictures.next(now), Some((SLIDE, "b".to_owned())));
    }

    /// One the renderer failed at is tried once a minute, and the page told when to ask; one there was no time
    /// for is tried by itself as long as somebody asks for it, and then no more.
    #[test]
    fn a_failure_waits_a_minute_and_no_time_a_moment_while_it_is_wanted() {
        let (pictures, now) = (Pictures::default(), Instant::now());
        let after = |ms| now + Duration::from_millis(ms);
        let mut first = later(pictures.ask(SLIDE, "a", now));
        pictures.look_is(SLIDE, Some("a".to_owned()), now);
        pictures.not_come(SLIDE, &PaintError::NotNow("late".to_owned()), now);
        assert!(first.try_recv().is_err(), "it goes on waiting");
        assert!(pictures.next(now).is_none());
        assert_eq!(pictures.next_at(now), Some(after(250)));
        assert!(pictures.next(after(250)).is_some());
        pictures.not_come(SLIDE, &PaintError::Failed("why".to_owned()), after(250));
        assert_eq!(first.try_recv(), Ok(Said::NotNow(Duration::from_secs(60))));
        assert_eq!(at_once(pictures.ask(SLIDE, "a", after(30_250))), Said::NotNow(Duration::from_secs(30)));
        assert!(pictures.next(after(60_249)).is_none());
        let asked = later(pictures.ask(SLIDE, "a", after(60_250)));
        assert!(pictures.next(after(60_250)).is_some());
        pictures.not_come(SLIDE, &PaintError::NotNow("late".to_owned()), after(60_250));
        drop(asked);
        assert!(pictures.next(after(70_000)).is_some(), "the page may still ask again");
        assert!(pictures.next(after(80_250)).is_none() && pictures.next_at(after(80_250)).is_none());
        assert!(pictures.map().kept.is_empty(), "nothing is kept of it");
    }

    /// Two pages at different clicks of a slide, and one that shows it whole: each gets the picture of its own.
    #[test]
    fn a_slide_has_a_picture_for_each_click_it_is_asked_at() {
        let look = "00ff00ff00ff00ff";
        assert_eq!([look, "ff", "00ff00ff00ff00ff01", "a"].map(step_asked), [None; 4]);
        assert_eq!(step_asked("00ff00ff00ff00ff0002"), Some(2));
        let (pictures, now) = (Pictures::default(), Instant::now());
        let mut asked = Vec::new();
        for look in [look.to_owned(), format!("{look}0001"), format!("{look}0002")] {
            let key = (SLIDE.0, None, step_asked(&look));
            let answer = later(pictures.ask(key, &look, now));
            pictures.look_is(key, Some(look.clone()), now);
            asked.push((key, look, answer));
        }
        for n in 0..3u8 {
            let (key, look) = pictures.next(now).expect("each is drawn");
            assert_eq!((key, &look), (asked[usize::from(n)].0, &asked[usize::from(n)].1));
            pictures.in_hand(key, &look);
            pictures.read(key, &look, Some(Bytes::from(vec![n])), now);
        }
        for (n, (key, look, answer)) in (0..).zip(&mut asked) {
            assert_eq!(answer.try_recv(), Ok(Said::Here(Bytes::from(vec![n]))), "{look}");
            assert_eq!(at_once(pictures.ask(*key, look, now)), Said::Here(Bytes::from(vec![n])), "{look}, kept");
        }
    }

    /// A page goes on through the clicks quicker than they are drawn: the one it waits for is next, and those
    /// it has gone past come after.
    #[test]
    fn a_click_somebody_waits_for_goes_before_those_gone_past() {
        let (pictures, now) = (Pictures::default(), Instant::now());
        let key = |step| (SLIDE.0, None, Some(step));
        let mut asked: Vec<_> = (1..=3)
            .map(|step| {
                let asked = later(pictures.ask(key(step), "a", now));
                pictures.look_is(key(step), Some("a".to_owned()), now);
                asked
            })
            .collect();
        let _waits = asked.pop();
        drop(asked);
        assert_eq!(pictures.next(now).map(|(key, _)| key), Some(key(3)));
        pictures.not_come(key(3), &PaintError::TooHeavy, now);
        assert_eq!(pictures.next(now).map(|(key, _)| key), Some(key(1)));
    }

    /// A picture that failed is behind one not tried yet, asked for after it.
    #[test]
    fn a_picture_that_failed_goes_behind_those_not_tried_yet() {
        let (pictures, now) = (Pictures::default(), Instant::now());
        let later_on = now + Duration::from_secs(1);
        let keys = [1, 2].map(|slide| (Uuid::from_u128(slide), None, None));
        let ask = |key, at| {
            let asked = later(pictures.ask(key, "a", at));
            pictures.look_is(key, Some("a".to_owned()), at);
            asked
        };
        let _one = ask(keys[0], now);
        assert_eq!(pictures.next(now).map(|(key, _)| (key, pictures.next_try(key))), Some((keys[0], Try::First)));
        pictures.not_come(keys[0], &PaintError::NotNow("slow".to_owned()), now);
        let _two = ask(keys[1], later_on);
        assert_eq!(pictures.next(later_on).map(|(key, _)| key), Some(keys[1]));
        pictures.not_come(keys[1], &PaintError::TooHeavy, later_on);
        let next = pictures.next(later_on).map(|(key, _)| (key, pictures.next_try(key)));
        assert_eq!(next, Some((keys[0], Try::Failed)));
    }

    /// Files that never come hold no place, and one that comes has its picture drawn, whole.
    #[test]
    fn a_picture_whose_file_is_being_read_holds_up_no_other() {
        let (pictures, now) = (Pictures::default(), Instant::now());
        let asked: Vec<_> = (1..=3)
            .map(|slide| {
                let key = (Uuid::from_u128(slide), None, None);
                let asked = later(pictures.ask(key, "a", now));
                pictures.look_is(key, Some("a".to_owned()), now);
                asked
            })
            .collect();
        for slide in 1..=2 {
            let (key, _) = pictures.next(now).expect("the next");
            assert_eq!(key.0, Uuid::from_u128(slide));
            pictures.reading(key, HashSet::from([format!("{slide}.png")]));
        }
        assert_eq!(pictures.next(now).map(|(key, _)| key.0), Some(Uuid::from_u128(3)));
        pictures.not_come((Uuid::from_u128(3), None, None), &PaintError::TooHeavy, now);
        assert!(pictures.next(now).is_none() && pictures.next_at(now).is_none(), "nothing to do until a file is there");
        pictures.file_read("2.png", now);
        assert_eq!(pictures.next(now).map(|(key, _)| key.0), Some(Uuid::from_u128(2)));
        drop(asked);
    }

    /// Two at once; the rest go on once one has been read back. A picture that came in a look the slide no
    /// longer has is kept from nobody and shown to nobody.
    #[test]
    fn two_are_drawn_at_once_and_a_picture_is_only_ever_its_own_look() {
        let (pictures, now) = (Pictures::default(), Instant::now());
        let keys = [1, 2, 3].map(|slide| (Uuid::from_u128(slide), None, None));
        let mut asked = keys.map(|key| {
            let asked = later(pictures.ask(key, "a", now));
            pictures.look_is(key, Some("a".to_owned()), now);
            asked
        });
        pictures.in_hand(keys[0], "a");
        assert_eq!(pictures.next(now).map(|(key, _)| key), Some(keys[1]), "not the one in hand again");
        pictures.in_hand(keys[1], "a");
        assert!(pictures.next(now).is_none() && pictures.next_at(now).is_none());
        let jpeg = Bytes::from_static(b"one");
        pictures.read(keys[0], "a", Some(jpeg.clone()), now);
        assert_eq!(asked[0].try_recv(), Ok(Said::Here(jpeg.clone())));
        assert_eq!(at_once(pictures.ask(keys[0], "a", now)), Said::Here(jpeg));
        assert_eq!(pictures.next(now).map(|(key, _)| key), Some(keys[2]));
        // Slide 2 changes while its picture is read back.
        let mut changed = later(pictures.ask(keys[1], "b", now));
        // (Slide 3's comes while a request for another look of it waits to be looked at.)
        let mut other = later(pictures.ask(keys[2], "b", now));
        pictures.in_hand(keys[2], "a");
        pictures.read(keys[2], "a", Some(Bytes::from_static(b"3")), now);
        assert_eq!(asked[2].try_recv(), Ok(Said::Here(Bytes::from_static(b"3"))));
        assert!(other.try_recv().is_err(), "never a picture under another look's address");
        pictures.look_is(keys[1], Some("b".to_owned()), now);
        assert_eq!(asked[1].try_recv(), Ok(Said::Moved("b".to_owned())));
        pictures.read(keys[1], "a", Some(Bytes::from_static(b"old")), now);
        assert!(changed.try_recv().is_err());
        assert_eq!(pictures.map().bytes, 4);
        pictures.look_is(keys[2], None, now);
        assert_eq!((other.try_recv(), pictures.map().bytes), (Ok(Said::Missing), 3));
        assert_eq!(pictures.next(now), Some((keys[1], "b".to_owned())));
        pictures.forget();
        let map = pictures.map();
        assert_eq!((map.bytes, map.kept.len()), (0, 2), "those looked at of late stay known");
    }

    #[test]
    fn past_the_most_a_page_is_told_to_ask_again_but_not_of_one_already_to_come() {
        let (pictures, now) = (Pictures::default(), Instant::now());
        let key = |slide: usize| (Uuid::from_u128(slide as u128), None, None);
        let asked: Vec<_> = (0..MOST_OWED).map(|slide| later(pictures.ask(key(slide), "a", now))).collect();
        assert_eq!(at_once(pictures.ask(key(MOST_OWED), "a", now)), Said::NotNow(ASK_AGAIN));
        let _joined = later(pictures.ask(key(0), "a", now));
        drop(asked);
        let later_on = now + STILL_WANTED;
        later(pictures.ask(key(MOST_OWED), "a", later_on));
    }
}
