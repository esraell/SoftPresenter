//! A thread that paints scenes on the processor ahead of the thread that shows them, where
//! slides are painted on the processor at all (a Raspberry Pi: see
//! [`slides_on_processor`](crate::slides_on_processor)).
//!
//! Painting a 1920 x 1080 slide takes a Pi 5 about 65 ms on one core. The thread that draws the
//! screens must not be held that long: it also steps fades, takes a video's pictures and
//! answers the window. So it asks for a scene here ([`Worker::ask`]), goes on with its work,
//! is woken when the picture is finished, and then only sends the finished pixels to the GPU.
//!
//! A scene is known by its content ([`key_of`]): the same scene built twice is one picture,
//! and a finished picture is found again by whoever draws that scene next (the window, then
//! the side of a fade that starts from it).
//!
//! What is kept: every picture the drawing now waited for asked for, and every one asked for
//! ahead (the next slide's), until the asker has asked anew twice ([`Worker::anew`]) without
//! asking for it, however many and however large they are: a drawing that waits for its
//! pictures must find them all, also while the asker is part way through asking again. Beyond
//! those, a few pictures used lately (`MOST_KEPT`, `MOST_KEPT_BYTES`), but none of a scene
//! drawn with a moving picture: a playing video's next picture makes it another scene, and
//! thirty of those a second would push out the pictures that are wanted again.

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use vello::Scene;
use vello::low_level::vello_encoding::{Patch, Transform};
use vello::peniko::color::cache_key::BitHash;

use crate::cpu::{Moving, NotDrawn, Painted, ProcessorPainter};

/// What a scene painted at a size is known by: two hashes of everything that decides its
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    hashes: (u64, u64),
    /// The scene is drawn with a moving picture: its picture is for now only.
    moves: bool,
}

impl Key {
    /// Whether the scene is drawn with a moving picture.
    pub(crate) fn moves(self) -> bool {
        self.moves
    }
}

/// The key of a scene painted `w` by `h`, on clear or on black. `moving` are the pictures whose
/// pixels change under one name (a playing video's, a fade's side), each with the count of
/// its changes: a scene drawn with one is another picture after each.
pub(crate) fn key_of(scene: &Scene, w: u32, h: u32, see_through: bool, moving: &[Moving]) -> Key {
    let mut moves = false;
    let mut hash = |seed: u64| {
        let mut state = std::collections::hash_map::DefaultHasher::new();
        seed.hash(&mut state);
        moves |= content(scene, w, h, see_through, moving, &mut state);
        state.finish()
    };
    let hashes = (hash(0x5350_2d72_656e_6465), hash(0x7061_696e_7465_7221));
    Key { hashes, moves }
}

/// Feeds everything that decides a scene's pixels to a hasher; true when it is drawn with one
/// of the moving pictures.
fn content(scene: &Scene, w: u32, h: u32, see_through: bool, moving: &[Moving], state: &mut impl Hasher) -> bool {
    let mut moves = false;
    let encoding = scene.encoding();
    (w, h, see_through).hash(state);
    let transform = |transform: &Transform, state: &mut dyn Hasher| {
        for part in transform.matrix.iter().chain(&transform.translation) {
            state.write_u32(part.to_bits());
        }
    };
    encoding.path_tags.len().hash(state);
    for tag in &encoding.path_tags {
        state.write_u8(tag.0);
    }
    encoding.path_data.hash(state);
    encoding.draw_tags.len().hash(state);
    for tag in &encoding.draw_tags {
        state.write_u32(tag.0);
    }
    encoding.draw_data.hash(state);
    encoding.transforms.len().hash(state);
    for placed in &encoding.transforms {
        transform(placed, state);
    }
    encoding.styles.len().hash(state);
    for style in &encoding.styles {
        (style.flags_and_miter_limit, style.line_width.to_bits()).hash(state);
    }
    let resources = &encoding.resources;
    resources.patches.len().hash(state);
    for patch in &resources.patches {
        match patch {
            Patch::Ramp { draw_data_offset, stops, extend, interpolation_alpha_space } => {
                (0u8, draw_data_offset, stops.start, stops.end, *extend as u8).hash(state);
                (*interpolation_alpha_space as u8).hash(state);
            }
            Patch::GlyphRun { index } => (1u8, index).hash(state),
            Patch::Image { draw_data_offset, image } => {
                let name = image.data.id();
                (2u8, draw_data_offset, name, image.width, image.height).hash(state);
                (image.format as u8, image.alpha_type as u8).hash(state);
                // A picture whose pixels change under its name: how many times they have.
                let moving = moving.iter().find(|moving| moving.id == name);
                moves |= moving.is_some();
                moving.map(|moving| moving.version).hash(state);
            }
        }
    }
    resources.color_stops.len().hash(state);
    for stop in &resources.color_stops {
        stop.bit_hash(state);
    }
    resources.glyphs.len().hash(state);
    for glyph in &resources.glyphs {
        (glyph.id, glyph.x.to_bits(), glyph.y.to_bits()).hash(state);
    }
    resources.normalized_coords.hash(state);
    resources.glyph_runs.len().hash(state);
    for run in &resources.glyph_runs {
        (run.font.data.id(), run.font.index, run.font_size.to_bits(), run.hint).hash(state);
        transform(&run.transform, state);
        for each in [&run.glyph_transform, &run.brush_transform] {
            each.is_some().hash(state);
            if let Some(each) = each {
                transform(each, state);
            }
        }
        // (Letters made bolder than their font are not painted here at all.)
        (run.font_embolden.amount.xx.to_bits(), run.font_embolden.amount.yy.to_bits()).hash(state);
        (run.normalized_coords.start, run.normalized_coords.end, run.glyphs.start, run.glyphs.end).hash(state);
        match &run.style {
            vello::peniko::Style::Fill(rule) => (0u8, *rule as u8).hash(state),
            vello::peniko::Style::Stroke(stroke) => {
                (1u8, stroke.width.to_bits(), stroke.miter_limit.to_bits()).hash(state);
                (stroke.join as u8, stroke.start_cap as u8, stroke.end_cap as u8).hash(state);
                stroke.dash_offset.to_bits().hash(state);
                for dash in &stroke.dash_pattern {
                    state.write_u64(dash.to_bits());
                }
            }
        }
        let at = &run.stream_offsets;
        (at.path_tags, at.path_data, at.draw_tags, at.draw_data, at.transforms, at.styles).hash(state);
    }
    moves
}

/// A scene asked for.
struct Job {
    key: Key,
    scene: Scene,
    w: u32,
    h: u32,
    see_through: bool,
    moving: Vec<Moving>,
    asked: Asked,
}

/// What a picture is asked for. Each is asked anew by itself ([`Worker::anew`]), and gives up
/// nothing that was asked for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    /// A drawing waited for now.
    Now,
    /// Later: the next slide.
    Ahead,
    /// The time on a stage screen, drawn beside a fade: anew for each second.
    Time,
}

/// When a picture was last asked for: in which asking for a drawing waited for now, in which
/// asking ahead, and in which asking for the time (0 for never). A scene waiting to be painted is
/// wanted while any is the asker's newest; a finished picture is kept one asking longer.
#[derive(Clone, Copy, Default)]
struct Asked {
    now: u64,
    ahead: u64,
    time: u64,
}

impl Asked {
    fn wanted(self, newest: Asked) -> bool {
        self.now == newest.now || self.ahead == newest.ahead || self.time == newest.time
    }

    /// True for a finished picture asked for in the newest asking or the one before. The
    /// thread may finish a picture while the asker is part way through asking anew: what it
    /// asked for last time and has not yet come to this time must not be let go in between,
    /// or it would be painted twice.
    fn kept(self, newest: Asked) -> bool {
        let lately = |asked: u64, newest: u64| asked != 0 && asked + 1 >= newest;
        lately(self.now, newest.now) || lately(self.ahead, newest.ahead) || lately(self.time, newest.time)
    }

    fn again(&mut self, what: For, newest: Asked) {
        match what {
            For::Now => self.now = newest.now,
            For::Ahead => self.ahead = newest.ahead,
            For::Time => self.time = newest.time,
        }
    }

    /// The later of two notes of one picture.
    fn later(self, other: Asked) -> Asked {
        Asked { now: self.now.max(other.now), ahead: self.ahead.max(other.ahead), time: self.time.max(other.time) }
    }
}

/// A finished picture, or why its scene cannot be painted on the processor, kept for whoever
/// draws that scene next.
struct Kept {
    key: Key,
    painted: Result<Arc<Painted>, NotDrawn>,
    /// When it was last asked for or taken, by the store's own count.
    used: u64,
    asked: Asked,
}

struct State {
    asked: VecDeque<Job>,
    /// The scene being painted now, and when it was last asked for.
    painting: Option<(Key, Asked)>,
    kept: Vec<Kept>,
    /// The asker's newest askings (see [`Worker::anew`]).
    newest: Asked,
    uses: u64,
    /// How many pictures the thread has painted, and how long they took in all.
    painted: u64,
    took: Duration,
    /// True once the painter that asks is gone: the thread ends.
    closing: bool,
}

struct Shared {
    state: Mutex<State>,
    asked: Condvar,
    /// Called, from the worker's thread, each time a scene asked for is finished.
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// How many finished pictures are kept, and the most bytes of them, while any is among them
/// that nobody has asked for in the newest askings (those are let go first, the one used
/// longest ago before the others; what is still asked for is always kept).
const MOST_KEPT: usize = 6;
const MOST_KEPT_BYTES: usize = 64 << 20;

/// The thread, and what is shared with it. It ends when this is let go (without being waited
/// for: the screens' thread is never held by a picture still being painted).
pub(crate) struct Worker {
    shared: Arc<Shared>,
}

impl Worker {
    /// Starts the thread. `wake` is called from it each time a scene asked for is finished
    /// (painted, or found not paintable); it must not wait.
    pub(crate) fn start(wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Worker> {
        let state = State {
            asked: VecDeque::new(),
            painting: None,
            kept: Vec::new(),
            // (Never 0, which says "never asked for".)
            newest: Asked { now: 1, ahead: 1, time: 1 },
            uses: 0,
            painted: 0,
            took: Duration::ZERO,
            closing: false,
        };
        let shared = Arc::new(Shared { state: Mutex::new(state), asked: Condvar::new(), wake: Box::new(wake) });
        let theirs = shared.clone();
        std::thread::Builder::new().name("slide painter".to_owned()).spawn(move || work(&theirs))?;
        Ok(Worker { shared })
    }

    /// The finished picture of a scene, if it is kept.
    pub(crate) fn finished(&self, key: Key) -> Option<Result<Arc<Painted>, NotDrawn>> {
        let mut state = self.shared.state();
        state.uses += 1;
        let uses = state.uses;
        let kept = state.kept.iter_mut().find(|kept| kept.key == key)?;
        kept.used = uses;
        Some(kept.painted.clone())
    }

    /// The asker asks anew: what it asked for before for the same (`what`), it no longer waits
    /// for unless it asks for it again. Scenes still waiting to be painted that nobody asks for
    /// any more are then not painted.
    pub(crate) fn anew(&self, what: For) {
        let mut state = self.shared.state();
        match what {
            For::Now => state.newest.now += 1,
            For::Ahead => state.newest.ahead += 1,
            For::Time => state.newest.time += 1,
        }
    }

    /// Nothing moves any more: the finished pictures go that nobody asked for in the newest
    /// askings, and those of scenes drawn with a moving picture. Otherwise they stay until
    /// others take their place (`keep`), which, once the screens are still, may be never:
    /// after two videos a Raspberry Pi 4 kept six 1080p pictures of them, 50 MB, with its
    /// screens clear. What the thread painted for the newest drawings stays, and the slide
    /// painted ahead. A picture the asker painted itself and kept here (`keep`) was never
    /// asked for, so it goes: its scene is painted again should it be drawn again.
    pub(crate) fn let_stale_go(&self) {
        let mut state = self.shared.state();
        let newest = state.newest;
        state.kept.retain(|kept| !kept.key.moves && kept.asked.kept(newest));
    }

    /// Asks for a scene, for the drawing waited for now or for something else (`what`): true
    /// when its picture is finished already (or it is known not to be paintable here), false when it is
    /// now being painted or waiting to be, in which case `wake` is called when it is finished.
    /// `scene` is only called for a scene not yet asked for. The picture is kept until the
    /// asker has asked anew twice without asking for it.
    pub(crate) fn ask(
        &self,
        key: Key,
        (w, h, see_through): (u32, u32, bool),
        what: For,
        scene: impl FnOnce() -> (Scene, Vec<Moving>),
    ) -> bool {
        let mut state = self.shared.state();
        state.uses += 1;
        let (uses, newest) = (state.uses, state.newest);
        if let Some(kept) = state.kept.iter_mut().find(|kept| kept.key == key) {
            kept.used = uses;
            kept.asked.again(what, newest);
            return true;
        }
        if let Some((_, asked)) = state.painting.as_mut().filter(|(painting, _)| *painting == key) {
            asked.again(what, newest);
            return false;
        }
        if let Some(at) = state.asked.iter().position(|job| job.key == key) {
            let waited_for = state.asked[at].asked.now == newest.now;
            state.asked[at].asked.again(what, newest);
            // One that waited only as painted ahead, or for an earlier drawing, is wanted now.
            if what == For::Now
                && !waited_for
                && let Some(job) = state.asked.remove(at)
            {
                put_in_line(&mut state.asked, job, newest);
            }
            return false;
        }
        let (scene, moving) = scene();
        // Whatever waits that nobody asks for any more gives way.
        state.asked.retain(|job| job.asked.wanted(newest));
        let mut asked = Asked::default();
        asked.again(what, newest);
        put_in_line(&mut state.asked, Job { key, scene, w, h, see_through, moving, asked }, newest);
        drop(state);
        self.shared.asked.notify_one();
        false
    }

    /// Keeps a picture painted elsewhere (on the asking thread) as if the thread had painted it.
    pub(crate) fn keep(&self, key: Key, painted: Result<Arc<Painted>, NotDrawn>) {
        keep(&mut self.shared.state(), key, painted, Asked::default());
    }

    /// True while a scene is being painted or waits to be.
    pub(crate) fn busy(&self) -> bool {
        let state = self.shared.state();
        state.painting.is_some() || !state.asked.is_empty()
    }

    /// How many pictures the thread has painted, and how long they took in all.
    pub(crate) fn painted(&self) -> (u64, Duration) {
        let state = self.shared.state();
        (state.painted, state.took)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut state = self.shared.state();
        state.closing = true;
        state.asked.clear();
        drop(state);
        self.shared.asked.notify_one();
    }
}

/// Puts a scene in line: one wanted now after the others wanted now and before every one
/// painted ahead or for the time, so that a slide or a Clear waits at most for the picture
/// being painted.
fn put_in_line(line: &mut VecDeque<Job>, job: Job, newest: Asked) {
    let ahead_from = line.iter().position(|waiting| waiting.asked.now != newest.now);
    match ahead_from {
        Some(at) if job.asked.now == newest.now => line.insert(at, job),
        _ => line.push_back(job),
    }
}

fn keep(state: &mut State, key: Key, painted: Result<Arc<Painted>, NotDrawn>, mut asked: Asked) {
    state.uses += 1;
    let (used, newest) = (state.uses, state.newest);
    // (One kept before under this key may have been asked for since.)
    if let Some(before) = state.kept.iter().find(|kept| kept.key == key) {
        asked = asked.later(before.asked);
    }
    // A picture of what moves is for now only: once nobody asks for it, it goes.
    state.kept.retain(|kept| kept.key != key && (!kept.key.moves || kept.asked.kept(newest)));
    state.kept.push(Kept { key, painted, used, asked });
    let bytes = |kept: &[Kept]| -> usize {
        kept.iter().map(|kept| kept.painted.as_ref().map_or(0, |painted| painted.bytes_held())).sum()
    };
    while state.kept.len() > MOST_KEPT || bytes(&state.kept) > MOST_KEPT_BYTES {
        let spare = (0..state.kept.len()).filter(|&at| !state.kept[at].asked.kept(newest) && state.kept[at].key != key);
        let Some(oldest) = spare.min_by_key(|&at| state.kept[at].used) else { break };
        state.kept.swap_remove(oldest);
    }
}

/// The thread's work: paints the scenes asked for, one after another, until the painter that
/// asks is gone.
fn work(shared: &Shared) {
    let mut painter = ProcessorPainter::new();
    loop {
        let job = {
            let mut state = shared.state();
            loop {
                if state.closing {
                    return;
                }
                if let Some(job) = state.asked.pop_front() {
                    state.painting = Some((job.key, job.asked));
                    break job;
                }
                state = shared.asked.wait(state).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let painting = Instant::now();
        // (A fault inside the painter is caught there, and said as a scene not painted.)
        let painted = painter.paint_kept(&job.scene, job.w, job.h, job.see_through, &job.moving);
        let took = painting.elapsed();
        // The scene and its pictures are let go before anyone is woken.
        let (key, job_asked) = (job.key, job.asked);
        drop(job);
        let mut state = shared.state();
        // (It may have been asked for again while it was painted.)
        let asked = state.painting.take().map_or(job_asked, |(_, asked)| asked);
        if painted.is_ok() {
            state.painted += 1;
            state.took += took;
        }
        if state.closing {
            return;
        }
        keep(&mut state, key, painted, asked);
        drop(state);
        (shared.wake)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use vello::kurbo::{Affine, Rect};
    use vello::peniko::{Color, Fill};

    fn square(red: u8, x: f64) -> Scene {
        let mut scene = Scene::new();
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(red, 0, 0, 255),
            None,
            &Rect::new(x, 10.0, x + 20.0, 30.0),
        );
        scene
    }

    /// A scene is known by what is in it: built twice it is one picture, and anything that
    /// changes its pixels (a colour, a place, the size, clear or black) makes it another.
    #[test]
    fn a_scene_is_known_by_its_content() {
        let key = |scene: &Scene| key_of(scene, 64, 48, false, &[]);
        assert_eq!(key(&square(200, 10.0)), key(&square(200, 10.0)));
        assert_ne!(key(&square(200, 10.0)), key(&square(201, 10.0)));
        assert_ne!(key(&square(200, 10.0)), key(&square(200, 10.5)));
        let scene = square(200, 10.0);
        assert_ne!(key_of(&scene, 64, 48, false, &[]), key_of(&scene, 64, 48, true, &[]));
        assert_ne!(key_of(&scene, 64, 48, false, &[]), key_of(&scene, 48, 64, false, &[]));
        assert_ne!(key(&scene), key(&Scene::new()));
    }

    /// The thread paints what is asked for and wakes the asker; the picture is then there for
    /// whoever asks again, the very bytes a painter on the asking thread paints. Asking twice
    /// paints once.
    #[test]
    fn the_thread_paints_what_is_asked_for_once_and_wakes_the_asker() {
        let (woken, wakes) = mpsc::channel();
        let woken = Mutex::new(woken);
        let worker = Worker::start(move || {
            let _ = woken.lock().unwrap_or_else(PoisonError::into_inner).send(());
        })
        .expect("a thread");
        let scene = square(200, 10.0);
        let key = key_of(&scene, 64, 48, false, &[]);
        assert!(worker.finished(key).is_none());
        let mut built = 0;
        let mut ask = |worker: &Worker| {
            worker.ask(key, (64, 48, false), For::Now, || {
                built += 1;
                (scene.clone(), Vec::new())
            })
        };
        assert!(!ask(&worker), "not painted yet");
        let again = ask(&worker);
        wakes.recv_timeout(Duration::from_secs(20)).expect("woken when the picture is finished");
        assert!(again || ask(&worker), "finished: asking says so");
        assert!(ask(&worker));
        assert_eq!(built, 1, "the scene was handed over once");
        assert_eq!(worker.painted().0, 1);
        assert!(!worker.busy());
        let painted = worker.finished(key).expect("kept").expect("painted");
        let here = ProcessorPainter::new().paint(&scene, 64, 48, false, &[]).expect("painted").to_vec();
        assert!(painted.bytes() == here, "the same pixels as painted on this thread");
        assert!(wakes.try_recv().is_err(), "woken once");
    }

    /// Only so many finished pictures are kept: the one used longest ago goes first, and one
    /// just used stays.
    #[test]
    fn the_pictures_used_longest_ago_are_let_go() {
        let (woken, wakes) = mpsc::channel();
        let woken = Mutex::new(woken);
        let worker = Worker::start(move || {
            let _ = woken.lock().unwrap_or_else(PoisonError::into_inner).send(());
        })
        .expect("a thread");
        let scenes: Vec<Scene> = (0..MOST_KEPT as u8 + 2).map(|n| square(100 + n, 10.0)).collect();
        let keys: Vec<Key> = scenes.iter().map(|scene| key_of(scene, 64, 48, false, &[])).collect();
        for (at, (scene, key)) in scenes.iter().zip(&keys).enumerate() {
            // (Each for a drawing of its own: the one before is no longer waited for.)
            worker.anew(For::Now);
            assert!(!worker.ask(*key, (64, 48, false), For::Now, || (scene.clone(), Vec::new())));
            wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
            // The first is asked for again each time: it is never the one used longest ago.
            assert!(worker.finished(keys[0]).is_some(), "after {at}");
        }
        let kept = keys.iter().filter(|key| worker.finished(**key).is_some()).count();
        assert_eq!(kept, MOST_KEPT);
        assert!(worker.finished(keys[1]).is_none(), "the second, used longest ago, went");
        assert!(worker.finished(*keys.last().expect("keys")).is_some());
    }

    /// A scene the processor's painter cannot paint is said so to whoever asks, not painted
    /// again and again; and the thread goes on to the next.
    #[test]
    fn a_scene_that_cannot_be_painted_is_said_so_once() {
        let (woken, wakes) = mpsc::channel();
        let woken = Mutex::new(woken);
        let worker = Worker::start(move || {
            let _ = woken.lock().unwrap_or_else(PoisonError::into_inner).send(());
        })
        .expect("a thread");
        let scene = square(200, 10.0);
        // Wider than the painter can hold.
        let key = key_of(&scene, 70_000, 48, false, &[]);
        assert!(!worker.ask(key, (70_000, 48, false), For::Now, || (scene.clone(), Vec::new())));
        wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
        assert!(matches!(worker.finished(key), Some(Err(NotDrawn::TooLarge))));
        assert!(worker.ask(key, (70_000, 48, false), For::Now, || unreachable!("not asked for again")));
        assert_eq!(worker.painted().0, 0);
        let fine = key_of(&scene, 64, 48, false, &[]);
        assert!(!worker.ask(fine, (64, 48, false), For::Now, || (scene.clone(), Vec::new())));
        wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
        assert!(worker.finished(fine).is_some_and(|painted| painted.is_ok()));
    }

    fn worker() -> (Worker, mpsc::Receiver<()>) {
        let (woken, wakes) = mpsc::channel();
        let woken = Mutex::new(woken);
        let worker = Worker::start(move || {
            let _ = woken.lock().unwrap_or_else(PoisonError::into_inner).send(());
        })
        .expect("a thread");
        (worker, wakes)
    }

    /// Waits until a scene's picture is finished. (After a round in which several were
    /// finished between two looks, wakes for the earlier ones are still to be read, so one
    /// wake does not say that this one is finished.)
    fn until_finished(worker: &Worker, wakes: &mpsc::Receiver<()>, key: Key) {
        while worker.finished(key).is_none() {
            wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
        }
    }

    /// Everything one drawing asks for is kept while the asker keeps asking for it, however
    /// many pictures that is: a drawing that waits for its pictures finds them all (a fade's
    /// two sides in every window and the preview), and each is painted once although the
    /// thread finishes pictures while the asker is part way through asking again. Once other
    /// drawings are asked for, only a few are kept.
    #[test]
    fn what_a_drawing_asks_for_is_kept_until_another_is_asked_for() {
        let (worker, wakes) = worker();
        let scenes: Vec<Scene> = (0..2 * MOST_KEPT as u8).map(|n| square(100 + n, 10.0)).collect();
        let keys: Vec<Key> = scenes.iter().map(|scene| key_of(scene, 64, 48, false, &[])).collect();
        let ask_all = |worker: &Worker| {
            worker.anew(For::Now);
            let asked = scenes.iter().zip(&keys);
            asked
                .map(|(scene, key)| worker.ask(*key, (64, 48, false), For::Now, || (scene.clone(), Vec::new())))
                .collect()
        };
        // As the screens' thread does: asks for all, and again each time it is woken.
        let mut ready: Vec<bool> = ask_all(&worker);
        while !ready.iter().all(|ready| *ready) {
            wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
            ready = ask_all(&worker);
        }
        assert_eq!(worker.painted().0, keys.len() as u64, "each was painted once");
        assert!(keys.iter().all(|key| worker.finished(*key).is_some()));
        // One asked for ahead meanwhile is kept with them.
        let next = square(99, 10.0);
        let next_key = key_of(&next, 64, 48, false, &[]);
        worker.anew(For::Ahead);
        assert!(!worker.ask(next_key, (64, 48, false), For::Ahead, || (next.clone(), Vec::new())));
        until_finished(&worker, &wakes, next_key);
        assert!(keys.iter().all(|key| worker.finished(*key).is_some()));
        // Another drawing, asked for twice: what the one before it asked for is kept only as
        // far as there is room, and the one asked for ahead still is.
        let other = square(98, 10.0);
        let other_key = key_of(&other, 64, 48, false, &[]);
        worker.anew(For::Now);
        assert!(!worker.ask(other_key, (64, 48, false), For::Now, || (other.clone(), Vec::new())));
        until_finished(&worker, &wakes, other_key);
        assert!(keys.iter().all(|key| worker.finished(*key).is_some()), "kept one asking longer");
        let another = square(97, 10.0);
        let another_key = key_of(&another, 64, 48, false, &[]);
        worker.anew(For::Now);
        assert!(worker.ask(other_key, (64, 48, false), For::Now, || unreachable!("kept")));
        assert!(!worker.ask(another_key, (64, 48, false), For::Now, || (another.clone(), Vec::new())));
        until_finished(&worker, &wakes, another_key);
        assert_eq!(keys.iter().filter(|key| worker.finished(**key).is_some()).count(), MOST_KEPT - 3);
        assert!(worker.finished(next_key).is_some() && worker.finished(other_key).is_some());
        assert!(worker.finished(another_key).is_some());
    }

    /// A playing video's pictures do not push out what is wanted again: the picture of a scene
    /// drawn with a moving picture goes as soon as nobody asks for it, whether the thread
    /// painted it or the asker did, and the slide painted ahead and the picture a fade will
    /// start from stay through any number of them.
    #[test]
    fn pictures_of_what_moves_are_kept_only_while_asked_for() {
        use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};
        let (worker, wakes) = worker();
        let video = ImageData {
            data: Blob::new(Arc::new(vec![0u8; 8 * 8 * 4])),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: 8,
            height: 8,
        };
        let frame = |version: u64| {
            let mut scene = Scene::new();
            scene.draw_image(&video, Affine::IDENTITY);
            let pixels = Some(Arc::new(vello_cpu::Pixmap::new(8, 8)));
            (scene, vec![Moving { id: video.data.id(), version, pixels }])
        };
        let key_of_frame = |version: u64| {
            let (scene, moving) = frame(version);
            key_of(&scene, 64, 48, false, &moving)
        };
        assert_ne!(key_of_frame(1), key_of_frame(2), "another picture of the video is another scene");
        assert!(key_of_frame(1).moves && !key_of(&square(1, 1.0), 64, 48, false, &frame(1).1).moves);
        // The slide on screen (painted by the asker), and the next painted ahead.
        let (shown, next) = (square(200, 10.0), square(201, 10.0));
        let (shown_key, next_key) = (key_of(&shown, 64, 48, false, &[]), key_of(&next, 64, 48, false, &[]));
        let painted = |scene: &Scene| ProcessorPainter::new().paint_kept(scene, 64, 48, false, &[]);
        worker.keep(shown_key, painted(&shown));
        worker.anew(For::Ahead);
        assert!(!worker.ask(next_key, (64, 48, false), For::Ahead, || (next.clone(), Vec::new())));
        wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
        for version in 1..=40 {
            let key = key_of_frame(version);
            worker.anew(For::Now);
            assert!(!worker.ask(key, (64, 48, false), For::Now, || frame(version)));
            wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
            assert!(worker.finished(key).is_some_and(|painted| painted.is_ok()), "picture {version}");
            // The asker paints another of its own for each (the preview's).
            let (scene, moving) = frame(version);
            let own = key_of(&scene, 32, 24, false, &moving);
            worker.keep(own, ProcessorPainter::new().paint_kept(&scene, 32, 24, false, &moving));
            if version > 2 {
                assert!(worker.finished(key_of_frame(version - 2)).is_none(), "an old picture is let go");
            }
        }
        assert!(worker.finished(shown_key).is_some(), "the slide on screen is still kept");
        assert!(worker.finished(next_key).is_some(), "and so is the one painted ahead");
        // The video stops and nothing moves: its last pictures go at once, the slides stay.
        assert!(worker.finished(key_of_frame(40)).is_some(), "kept while it may be asked for again");
        worker.let_stale_go();
        assert!(worker.finished(key_of_frame(40)).is_none() && worker.finished(key_of_frame(39)).is_none());
        assert!(worker.finished(next_key).is_some(), "the slide painted ahead stays");
        assert!(worker.finished(shown_key).is_none(), "the asker's own picture was never asked for");
    }

    /// What is wanted now is painted before what is painted ahead, whenever it was asked for: a
    /// Clear and then a slide, while the next slide waits for each of three screens. So is one
    /// that already waits as painted ahead, once it is wanted now.
    #[test]
    fn what_is_wanted_now_goes_before_what_is_painted_ahead() {
        // The thread is held in its wake after each picture until it is let on.
        let (woken, wakes) = mpsc::channel();
        let (on, held) = mpsc::channel::<()>();
        let (woken, held) = (Mutex::new(woken), Mutex::new(held));
        let worker = Worker::start(move || {
            let _ = woken.lock().unwrap_or_else(PoisonError::into_inner).send(());
            let _ = held.lock().unwrap_or_else(PoisonError::into_inner).recv();
        })
        .expect("a thread");
        let scenes: Vec<Scene> = (0..6u8).map(|n| square(100 + n, 10.0)).collect();
        let keys: Vec<Key> = scenes.iter().map(|scene| key_of(scene, 64, 48, false, &[])).collect();
        let ask = |at: usize, what: For| {
            assert!(!worker.ask(keys[at], (64, 48, false), what, || (scenes[at].clone(), Vec::new())));
        };
        let wake = || wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
        // The slide on screen is painted, then the next for three screens is asked for ahead.
        ask(0, For::Now);
        wake();
        worker.anew(For::Ahead);
        (1..=3).for_each(|at| ask(at, For::Ahead));
        // The screens as they are cleared, two of them, and with them the last one painted ahead.
        worker.anew(For::Now);
        [4, 5, 3].into_iter().for_each(|at| ask(at, For::Now));
        // (Asked for again while it waits, it keeps its place.)
        ask(4, For::Now);
        let mut order = Vec::new();
        for _ in 0..5 {
            on.send(()).expect("the thread is there");
            wake();
            let finished = (1..6).filter(|&at| worker.finished(keys[at]).is_some());
            let new: Vec<usize> = finished.filter(|at| !order.contains(at)).collect();
            order.extend(new);
        }
        assert_eq!(order, [4, 5, 3, 1, 2]);
        drop(on);
    }

    /// The seconds of a long fade: a newer one lets the older go, so that they never pile up (ten
    /// of 8 MB for each stage screen, kept until the second drawing after the fade), and none of
    /// them pushes out the fade's two sides or the slide painted ahead.
    #[test]
    fn a_newer_time_lets_the_older_go_and_nothing_else() {
        let (worker, wakes) = worker();
        let paint = |red: u8, what: For| {
            let scene = square(red, 10.0);
            let key = key_of(&scene, 64, 48, false, &[]);
            assert!(!worker.ask(key, (64, 48, false), what, || (scene.clone(), Vec::new())));
            until_finished(&worker, &wakes, key);
            key
        };
        worker.anew(For::Now);
        let sides = [paint(1, For::Now), paint(2, For::Now)];
        worker.anew(For::Ahead);
        let next = paint(3, For::Ahead);
        let times: Vec<Key> = (0..10)
            .map(|second| {
                worker.anew(For::Time);
                paint(100 + second, For::Time)
            })
            .collect();
        let kept = worker.shared.state().kept.len();
        assert!(kept <= MOST_KEPT, "{kept} pictures are kept");
        assert!(sides.iter().all(|side| worker.finished(*side).is_some()), "the fade's two sides stay");
        assert!(worker.finished(next).is_some(), "and the slide painted ahead");
        assert!(times.last().is_some_and(|newest| worker.finished(*newest).is_some()), "and the time it is");
        assert!(worker.finished(times[0]).is_none(), "the first second went");
    }

    /// With the screens still, what nobody asked for in the newest askings goes.
    #[test]
    fn at_rest_only_what_was_asked_for_lately_is_kept() {
        let (worker, wakes) = worker();
        let scenes: Vec<Scene> = (0..4u8).map(|n| square(100 + n, 10.0)).collect();
        let keys: Vec<Key> = scenes.iter().map(|scene| key_of(scene, 64, 48, false, &[])).collect();
        // Four drawings, each asking anew for a scene of its own.
        for (scene, key) in scenes.iter().zip(&keys) {
            worker.anew(For::Now);
            assert!(!worker.ask(*key, (64, 48, false), For::Now, || (scene.clone(), Vec::new())));
            wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
        }
        assert!(keys.iter().all(|key| worker.finished(*key).is_some()), "all four are kept while there is room");
        worker.let_stale_go();
        let left: Vec<bool> = keys.iter().map(|key| worker.finished(*key).is_some()).collect();
        assert_eq!(left, [false, false, true, true], "the newest asking's and the one before's stay");
    }
}
