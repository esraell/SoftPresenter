//! Works out what the window's thumbnails of slides draw, on a thread of its own.
//!
//! Setting a slide's words can need a font no slide has used yet: the system is asked for the
//! family and its files are read. On a computer whose disk is busy that took a quarter of a
//! second for two small files, and the window stood still for it when a presentation was chosen.
//! So the window only asks here, goes on showing the thumbnail it had (or a plain tile), and
//! paints the finished scene in a later frame. Painting stays with the window's own painter.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use sp_model::{ImageFit, Slide, Theme, Uuid};
use sp_render::{Built, Fonts, Layers, Picture, build_layers};

/// Scenes asked for and not painted yet, at most: the rest are asked for in later frames, so
/// what has been scrolled past isn't worked out before what is in sight.
const MOST_AHEAD: usize = 12;

/// What a thumbnail is worked out from, owned so the window can go on.
pub struct Asked {
    pub slide: Slide,
    pub media: Option<(Picture, ImageFit)>,
    pub theme: Theme,
    pub size: (u32, u32),
}

/// A finished scene, and the picture files it was drawn without because they are being read.
pub struct Made {
    pub built: Built,
    pub pending: HashSet<String>,
    /// How long working it out took.
    pub took: Duration,
    /// Its slide has changed since it was asked for: shown, as it is newer than what is there,
    /// and asked for again. So a tile follows a slide that changes at every frame.
    pub outdated: bool,
}

struct Job {
    number: u64,
    /// The slide it is drawn from, when its key is that of the slide in a theme version.
    of: Uuid,
    size: (u32, u32),
    /// The addresses of the web page boxes it shows.
    pages: Vec<String>,
    /// The frame it was last wanted in.
    wanted: u64,
    /// The picture files read since it was asked for: a scene drawn without one is out of date.
    read: HashSet<String>,
    /// See [`Made::outdated`].
    outdated: bool,
    made: Option<Made>,
}

/// What became of asking for a scene.
pub enum Answer {
    Ready(Box<Made>),
    /// Being worked out, or put off until fewer are.
    Later,
    /// There is no thread to work it out: the caller does.
    Here,
}

pub struct Scenes {
    jobs: HashMap<Uuid, Job>,
    asked: Option<Sender<(Uuid, u64, Asked)>>,
    made: Receiver<(Uuid, u64, Made)>,
    /// The numbers of the jobs still wanted: its thread passes over the others, so the slides in
    /// sight never wait behind those of songs gone past.
    wanted: Arc<Mutex<HashSet<u64>>>,
    number: u64,
    frame: u64,
}

impl Scenes {
    pub fn new() -> Scenes {
        let mut fonts = None;
        Scenes::made_by(move |asked| make(fonts.get_or_insert_with(Fonts::new), asked))
    }

    fn made_by(mut make: impl FnMut(&Asked) -> Made + Send + 'static) -> Scenes {
        let (asked, asked_for) = channel::<(Uuid, u64, Asked)>();
        let (finished, made) = channel();
        let wanted = Arc::new(Mutex::new(HashSet::new()));
        let still = wanted.clone();
        let started = std::thread::Builder::new().name("thumbnails".to_owned()).spawn(move || {
            // As the window's own thread draws a web page box with no picture yet.
            sp_render::show_placeholders(true);
            for (key, number, asked) in asked_for {
                if !still.lock().unwrap_or_else(PoisonError::into_inner).contains(&number) {
                    continue;
                }
                // (The system's fonts are asked for on the way: `main_pool`.)
                let made = crate::main_pool::pass(|| make(&asked));
                if finished.send((key, number, made)).is_err() {
                    break;
                }
            }
        });
        if let Err(error) = &started {
            crate::applog::problem("window", &format!("Thumbnails are worked out by the window itself: {error}"));
        }
        Scenes { jobs: HashMap::new(), asked: started.is_ok().then_some(asked), made, wanted, number: 0, frame: 0 }
    }

    /// Call once at the start of each frame: takes in what is finished, and lets go of what was
    /// wanted in neither of the last two frames.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        self.take_in();
        let frame = self.frame;
        self.jobs.retain(|_, job| job.wanted + 2 >= frame);
        self.say_wanted();
    }

    fn say_wanted(&self) {
        let mut wanted = self.wanted.lock().unwrap_or_else(PoisonError::into_inner);
        wanted.clear();
        wanted.extend(self.jobs.values().map(|job| job.number));
    }

    fn take_in(&mut self) {
        while let Ok((key, number, made)) = self.made.try_recv() {
            let Some(job) = self.jobs.get_mut(&key).filter(|job| job.number == number) else { continue };
            job.outdated |= !made.pending.is_disjoint(&job.read);
            job.made = Some(made);
        }
    }

    /// Whether [`Scenes::get`] would give the scene for the thumbnail under `key` now (or leaves it to the
    /// caller).
    pub fn ready(&self, key: Uuid, size: (u32, u32)) -> bool {
        self.asked.is_none() || self.jobs.get(&key).is_some_and(|job| job.size == size && job.made.is_some())
    }

    /// The scene for the thumbnail kept under `key`, taken if it is finished and `take` says it
    /// can be painted now; asked for if it isn't being worked out yet.
    pub fn get(
        &mut self,
        (key, of): (Uuid, Uuid),
        size: (u32, u32),
        take: bool,
        pages: impl FnOnce() -> Vec<String>,
        asked: impl FnOnce() -> Asked,
    ) -> Answer {
        if self.asked.is_none() {
            return Answer::Here;
        }
        if self.jobs.get(&key).is_some_and(|job| job.size != size) {
            self.jobs.remove(&key);
        }
        if let Some(job) = self.jobs.get_mut(&key) {
            job.wanted = self.frame;
            if take && let Some(mut made) = job.made.take() {
                made.outdated = job.outdated;
                self.jobs.remove(&key);
                return Answer::Ready(Box::new(made));
            }
            return Answer::Later;
        }
        if self.jobs.len() >= MOST_AHEAD {
            return Answer::Later;
        }
        self.number += 1;
        let number = self.number;
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner).insert(number);
        if self.asked.as_ref().is_none_or(|tx| tx.send((key, number, asked())).is_err()) {
            // Its thread has ended (a panic, which the log has): the window works them out.
            self.asked = None;
            self.jobs.clear();
            return Answer::Here;
        }
        let job = Job {
            number,
            of,
            size,
            pages: pages(),
            wanted: self.frame,
            read: HashSet::new(),
            outdated: false,
            made: None,
        };
        self.jobs.insert(key, job);
        Answer::Later
    }

    /// A slide has changed: its scenes, and those of it in theme versions, are out of date.
    pub fn changed(&mut self, slide: Uuid) {
        self.out_of_date(|key, job| *key == slide || job.of == slide);
    }

    /// A page whose address `shows` says yes to has a new picture.
    pub fn page_changed(&mut self, shows: impl Fn(&str) -> bool) {
        self.out_of_date(|_, job| job.pages.iter().any(|url| shows(url)));
    }

    /// Everything shown has changed.
    pub fn all_changed(&mut self) {
        self.out_of_date(|_, _| true);
    }

    /// A picture file has been read: scenes drawn without it are out of date.
    pub fn picture_read(&mut self, file: &str) {
        for job in self.jobs.values_mut() {
            match &job.made {
                Some(made) => job.outdated |= made.pending.contains(file),
                None => drop(job.read.insert(file.to_owned())),
            }
        }
    }

    fn out_of_date(&mut self, which: impl Fn(&Uuid, &Job) -> bool) {
        for (_, job) in self.jobs.iter_mut().filter(|(key, job)| which(key, job)) {
            job.outdated = true;
        }
    }

    /// Lets go of the scenes `keep` doesn't say to keep.
    pub fn clear_except(&mut self, keep: impl Fn(&Uuid) -> bool) {
        self.jobs.retain(|key, _| keep(key));
        self.say_wanted();
    }
}

fn make(fonts: &mut Fonts, asked: &Asked) -> Made {
    let began = Instant::now();
    let (w, h) = asked.size;
    let layers = Layers {
        slide: Some(&asked.slide),
        media: asked.media.as_ref().map(|(picture, _)| picture),
        media_fit: asked.media.as_ref().map_or(ImageFit::Fill, |(_, fit)| *fit),
        ..Layers::default()
    };
    let (built, pending) = sp_render::with_async_pictures(|| build_layers(fonts, &layers, &asked.theme, w, h));
    Made { built, pending, took: began.elapsed(), outdated: false }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const SIZE: (u32, u32) = (480, 270);

    fn asked() -> Asked {
        let song = sp_model::parse_song_text("Song", "Morning light");
        Asked { slide: song.groups[0].slides[0].clone(), media: None, theme: Theme::builtin(), size: SIZE }
    }

    /// Scenes whose thread waits for a word before each, as it waits for a slow disk, and draws
    /// them without `pending`.
    pub(crate) fn slow(pending: &'static [&'static str]) -> (Scenes, Sender<()>) {
        let (go, wait) = channel();
        let mut fonts = Fonts::bundled_only();
        let scenes = Scenes::made_by(move |asked| {
            let _ = wait.recv();
            let mut made = make(&mut fonts, asked);
            made.pending.extend(pending.iter().map(|file| (*file).to_owned()));
            made
        });
        (scenes, go)
    }

    /// Scenes whose thread has gone: the window works them out itself, at once.
    pub(crate) fn by_the_window() -> Scenes {
        Scenes { asked: None, ..slow(&[]).0 }
    }

    fn ask(scenes: &mut Scenes, key: Uuid) -> Answer {
        scenes.get((key, key), SIZE, true, Vec::new, asked)
    }

    /// Frames until the scene is there, and whether it is out of date. Given long: on a computer
    /// with much else to do its thread may not get half a second of work in a second.
    fn comes(scenes: &mut Scenes, key: Uuid) -> Option<bool> {
        comes_within(Duration::from_secs(20), scenes, key)
    }

    /// The same, `None` when `within` has gone without it.
    fn comes_within(within: Duration, scenes: &mut Scenes, key: Uuid) -> Option<bool> {
        let until = Instant::now() + within;
        while Instant::now() < until {
            scenes.begin_frame();
            if let Answer::Ready(made) = ask(scenes, key) {
                return Some(made.outdated);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }

    #[test]
    fn a_scene_that_waits_for_the_disk_is_later_and_comes_once() {
        let (mut scenes, go) = slow(&[]);
        let key = Uuid::new_v4();
        assert_eq!(comes_within(Duration::from_millis(500), &mut scenes, key), None, "the frames go on without it");
        go.send(()).expect("its thread");
        assert_eq!(comes(&mut scenes, key), Some(false));
        assert!(matches!(ask(&mut scenes, key), Answer::Later), "taken once: asked for anew");
    }

    #[test]
    fn a_slide_changed_while_it_is_worked_out_is_shown_and_worked_out_again() {
        let (mut scenes, go) = slow(&[]);
        let (version, slide) = (Uuid::new_v4(), Uuid::new_v4());
        assert!(matches!(scenes.get((version, slide), SIZE, true, Vec::new, asked), Answer::Later));
        // At every frame, as while a slider is dragged: what was asked for comes all the same.
        scenes.changed(slide);
        scenes.changed(slide);
        go.send(()).expect("its thread");
        assert_eq!(comes(&mut scenes, version), Some(true));
        assert!(matches!(ask(&mut scenes, version), Answer::Later));
        go.send(()).expect("its thread");
        assert_eq!(comes(&mut scenes, version), Some(false), "the one asked for since is as the slide is");
    }

    #[test]
    fn a_picture_read_while_a_scene_is_worked_out_or_waits_has_it_worked_out_again() {
        let (mut scenes, go) = slow(&["photo.png"]);
        let key = Uuid::new_v4();
        for read_first in [true, false] {
            assert!(matches!(ask(&mut scenes, key), Answer::Later));
            scenes.picture_read("other.png");
            if read_first {
                scenes.picture_read("photo.png");
            }
            go.send(()).expect("its thread");
            let until = Instant::now() + Duration::from_secs(5);
            while scenes.jobs[&key].made.is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
                scenes.take_in();
            }
            assert_eq!(scenes.jobs[&key].outdated, read_first);
            scenes.picture_read("photo.png");
            assert_eq!(comes(&mut scenes, key), Some(true), "nothing would say again that it is there");
        }
    }

    /// Quick choices one after another, back again, and edits meanwhile: every scene comes under
    /// its own slide, and what stays is of the slide's words as they are now.
    #[test]
    fn quick_choices_and_edits_never_mix_up_slides_or_keep_old_words() {
        // Each scene says the words it was made from, in place of the pictures it waits for.
        let (go, wait) = channel::<()>();
        let mut fonts = Fonts::bundled_only();
        let mut scenes = Scenes::made_by(move |asked| {
            let _ = wait.recv();
            let words = asked.slide.objects.iter().filter_map(|object| match &object.kind {
                sp_model::ObjectKind::Text { text, .. } => Some(text.clone()),
                _ => None,
            });
            Made { pending: words.collect(), ..make(&mut fonts, asked) }
        });
        let asked_with = |words: &str| {
            let slide = sp_model::parse_song_text("Song", words).groups[0].slides[0].clone();
            Asked { slide, media: None, theme: Theme::builtin(), size: SIZE }
        };
        let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
        let mut words = HashMap::from([(first, "one"), (second, "two")]);
        let ask = |scenes: &mut Scenes, words: &HashMap<Uuid, &str>, key: Uuid| {
            scenes.begin_frame();
            match scenes.get((key, key), SIZE, true, Vec::new, || asked_with(words[&key])) {
                Answer::Ready(made) => Some((made.pending.into_iter().collect::<String>(), made.outdated)),
                Answer::Later => None,
                Answer::Here => panic!("its thread has ended"),
            }
        };
        // Chosen: the first song, the second, then the first again with new words, none finished.
        assert_eq!(ask(&mut scenes, &words, first), None);
        scenes.clear_except(|_| false);
        assert_eq!(ask(&mut scenes, &words, second), None);
        scenes.clear_except(|_| false);
        words.insert(first, "one again");
        assert_eq!(ask(&mut scenes, &words, first), None);
        // Edited once more while it is worked out.
        words.insert(first, "one at last");
        scenes.changed(first);
        for _ in 0..8 {
            go.send(()).expect("its thread");
        }
        let until = Instant::now() + Duration::from_secs(20);
        let mut shown = HashMap::new();
        while Instant::now() < until && shown.len() < 2 {
            for key in [first, second] {
                if !shown.contains_key(&key)
                    && let Some((said, outdated)) = ask(&mut scenes, &words, key)
                {
                    if outdated {
                        assert_eq!(
                            (key, said.as_str()),
                            (first, "one again"),
                            "only the scene asked for before the edit"
                        );
                    } else {
                        shown.insert(key, said);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(shown, HashMap::from([(first, "one at last".to_owned()), (second, "two".to_owned())]));
    }

    /// Songs gone past quickly aren't worked out: the one in sight comes next.
    #[test]
    fn what_was_gone_past_is_not_worked_out() {
        let (go, wait) = channel::<()>();
        let (says, said) = channel();
        let mut fonts = Fonts::bundled_only();
        let mut scenes = Scenes::made_by(move |asked| {
            let _ = says.send(asked.slide.id);
            let _ = wait.recv();
            make(&mut fonts, asked)
        });
        let choose = |scenes: &mut Scenes| {
            scenes.clear_except(|_| false);
            scenes.begin_frame();
            let (key, asked) = (Uuid::new_v4(), asked());
            let slide = asked.slide.id;
            assert!(matches!(scenes.get((key, key), SIZE, true, Vec::new, || asked), Answer::Later));
            slide
        };
        let first = choose(&mut scenes);
        let within = Duration::from_secs(20);
        assert_eq!(said.recv_timeout(within), Ok(first), "begun");
        for _ in 0..5 {
            choose(&mut scenes);
        }
        let last = choose(&mut scenes);
        for _ in 0..7 {
            go.send(()).expect("its thread");
        }
        assert_eq!(said.recv_timeout(within), Ok(last));
    }

    #[test]
    fn only_so_many_are_worked_out_ahead_and_ones_out_of_sight_are_let_go() {
        let (mut scenes, _go) = slow(&[]);
        for _ in 0..MOST_AHEAD + 5 {
            assert!(matches!(ask(&mut scenes, Uuid::new_v4()), Answer::Later));
        }
        assert_eq!(scenes.jobs.len(), MOST_AHEAD);
        for _ in 0..3 {
            scenes.begin_frame();
        }
        assert!(scenes.jobs.is_empty());
    }

    #[test]
    fn the_window_works_them_out_itself_once_the_thread_has_ended() {
        let mut scenes = Scenes::made_by(|_| panic!("a scene that can't be worked out (this test's own)"));
        let until = Instant::now() + Duration::from_secs(5);
        while !matches!(ask(&mut scenes, Uuid::new_v4()), Answer::Here) {
            assert!(Instant::now() < until, "still asking a thread that has ended");
            scenes.begin_frame();
            scenes.jobs.clear();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
