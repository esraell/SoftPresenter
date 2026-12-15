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
pub(crate) struct Key(u64, u64);

/// The key of a scene painted `w` by `h`, on clear or on black. `moving` are the pictures whose
/// pixels change under one name (a playing video's, a fade's side), each with the count of
/// its changes: a scene drawn with one is another picture after each.
pub(crate) fn key_of(scene: &Scene, w: u32, h: u32, see_through: bool, moving: &[Moving]) -> Key {
    let hash = |seed: u64| {
        let mut state = std::collections::hash_map::DefaultHasher::new();
        seed.hash(&mut state);
        content(scene, w, h, see_through, moving, &mut state);
        state.finish()
    };
    Key(hash(0x5350_2d72_656e_6465), hash(0x7061_696e_7465_7221))
}

fn content(scene: &Scene, w: u32, h: u32, see_through: bool, moving: &[Moving], state: &mut impl Hasher) {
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
                moving.iter().find(|moving| moving.id == name).map(|moving| moving.version).hash(state);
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
}

/// A scene asked for.
struct Job {
    key: Key,
    scene: Scene,
    w: u32,
    h: u32,
    see_through: bool,
    moving: Vec<Moving>,
}

/// A finished picture, or why its scene cannot be painted on the processor, kept for whoever
/// draws that scene next.
struct Kept {
    key: Key,
    painted: Result<Arc<Painted>, NotDrawn>,
    /// When it was last asked for or taken, by the store's own count.
    used: u64,
}

#[derive(Default)]
struct State {
    asked: VecDeque<Job>,
    /// The scene being painted now.
    painting: Option<Key>,
    kept: Vec<Kept>,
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

/// The most scenes waiting to be painted: one asked for beyond that takes the place of the one
/// that has waited longest, which nobody is likely to want any more.
const MOST_ASKED: usize = 4;
/// How many finished pictures are kept, and the most bytes of them (two are always kept: a
/// fade's two sides).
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
        let shared =
            Arc::new(Shared { state: Mutex::new(State::default()), asked: Condvar::new(), wake: Box::new(wake) });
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

    /// Asks for a scene: true when its picture is finished already (or it is known not to be
    /// paintable here), false when it is now being painted or waiting to be, in which case
    /// `wake` is called when it is finished. `scene` is only called for a scene not yet asked
    /// for.
    pub(crate) fn ask(
        &self,
        key: Key,
        (w, h, see_through): (u32, u32, bool),
        scene: impl FnOnce() -> (Scene, Vec<Moving>),
    ) -> bool {
        let mut state = self.shared.state();
        state.uses += 1;
        let uses = state.uses;
        if let Some(kept) = state.kept.iter_mut().find(|kept| kept.key == key) {
            kept.used = uses;
            return true;
        }
        if state.painting == Some(key) || state.asked.iter().any(|job| job.key == key) {
            return false;
        }
        let (scene, moving) = scene();
        if state.asked.len() >= MOST_ASKED {
            state.asked.pop_front();
        }
        state.asked.push_back(Job { key, scene, w, h, see_through, moving });
        drop(state);
        self.shared.asked.notify_one();
        false
    }

    /// Keeps a picture painted elsewhere (on the asking thread) as if the thread had painted it.
    pub(crate) fn keep(&self, key: Key, painted: Result<Arc<Painted>, NotDrawn>) {
        keep(&mut self.shared.state(), key, painted);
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

fn keep(state: &mut State, key: Key, painted: Result<Arc<Painted>, NotDrawn>) {
    state.uses += 1;
    let used = state.uses;
    state.kept.retain(|kept| kept.key != key);
    state.kept.push(Kept { key, painted, used });
    let bytes = |kept: &[Kept]| -> usize {
        kept.iter().map(|kept| kept.painted.as_ref().map_or(0, |painted| painted.bytes_held())).sum()
    };
    while state.kept.len() > 2 && (state.kept.len() > MOST_KEPT || bytes(&state.kept) > MOST_KEPT_BYTES) {
        let Some(oldest) = (0..state.kept.len()).min_by_key(|&at| state.kept[at].used) else { break };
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
                    state.painting = Some(job.key);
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
        let key = job.key;
        drop(job);
        let mut state = shared.state();
        state.painting = None;
        if painted.is_ok() {
            state.painted += 1;
            state.took += took;
        }
        if state.closing {
            return;
        }
        keep(&mut state, key, painted);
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
            worker.ask(key, (64, 48, false), || {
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
            assert!(!worker.ask(*key, (64, 48, false), || (scene.clone(), Vec::new())));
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
        assert!(!worker.ask(key, (70_000, 48, false), || (scene.clone(), Vec::new())));
        wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
        assert!(matches!(worker.finished(key), Some(Err(NotDrawn::TooLarge))));
        assert!(worker.ask(key, (70_000, 48, false), || unreachable!("not asked for again")));
        assert_eq!(worker.painted().0, 0);
        let fine = key_of(&scene, 64, 48, false, &[]);
        assert!(!worker.ask(fine, (64, 48, false), || (scene.clone(), Vec::new())));
        wakes.recv_timeout(Duration::from_secs(20)).expect("woken");
        assert!(worker.finished(fine).is_some_and(|painted| painted.is_ok()));
    }
}
