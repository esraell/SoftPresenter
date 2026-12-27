//! A song as a step of the history keeps it ([`crate::ShowStep::Song`]): each of its slides that is the same
//! in the step beside it is held once for both. A hundred steps of a presentation of three hundred slides
//! hold it once, and the slides that were changed, not a hundred copies of it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sp_model::{Group, Presentation, Slide, Uuid};

/// A song as it was, put together again by [`KeptSong::song`]. It needs no other step for that: those before
/// and after it may go.
#[derive(Clone)]
pub(crate) struct KeptSong {
    /// All of it but the slides: its groups are empty.
    rest: Presentation,
    /// The slides of each group.
    slides: Vec<Vec<Arc<Held>>>,
}

/// A slide, and about how many bytes it takes ([`bytes_of`]).
struct Held {
    slide: Slide,
    bytes: usize,
}

impl KeptSong {
    /// Keeps a song. A slide `beside` has too, just as it is, is shared with that step; which one a slide is
    /// set beside goes by its id, and nothing else does.
    pub(crate) fn of(song: &Presentation, beside: &[&KeptSong]) -> KeptSong {
        let mut had: HashMap<Uuid, Vec<&Arc<Held>>> = HashMap::new();
        for held in beside.iter().flat_map(|kept| kept.slides.iter().flatten()) {
            had.entry(held.slide.id).or_default().push(held);
        }
        let keep = |slide: &Slide| {
            let same = had.get(&slide.id).and_then(|had| had.iter().find(|held| held.slide == *slide));
            same.map_or_else(
                || Arc::new(Held { slide: slide.clone(), bytes: bytes_of(slide) }),
                |held| Arc::clone(held),
            )
        };
        // (Every field by its name: one added to a song has to be kept here too.)
        let Presentation { id, title, groups, copyright, theme, arrangements, arrangement, loops, transition, catalog } =
            song;
        let slides = groups.iter().map(|group| group.slides.iter().map(keep).collect()).collect();
        let without = |Group { id, name, color, slides: _ }: &Group| Group {
            id: *id,
            name: name.clone(),
            color: *color,
            slides: Vec::new(),
        };
        let rest = Presentation {
            id: *id,
            title: title.clone(),
            groups: groups.iter().map(without).collect(),
            copyright: copyright.clone(),
            theme: *theme,
            arrangements: arrangements.clone(),
            arrangement: *arrangement,
            loops: *loops,
            transition: *transition,
            catalog: catalog.clone(),
        };
        KeptSong { rest, slides }
    }

    /// The song, just as it was kept.
    pub(crate) fn song(&self) -> Presentation {
        let mut song = self.rest.clone();
        for (group, slides) in song.groups.iter_mut().zip(&self.slides) {
            group.slides = slides.iter().map(|held| held.slide.clone()).collect();
        }
        song
    }

    pub(crate) fn id(&self) -> Uuid {
        self.rest.id
    }

    pub(crate) fn title(&self) -> &str {
        &self.rest.title
    }

    pub(crate) fn slides(&self) -> impl Iterator<Item = &Slide> {
        self.slides.iter().flatten().map(|held| &held.slide)
    }

    /// About how many bytes its slides take that aren't `seen` yet; they are from now on.
    pub(crate) fn bytes_beside(&self, seen: &mut HashSet<usize>) -> usize {
        let new = self.slides.iter().flatten().filter(|held| seen.insert(Arc::as_ptr(held) as usize));
        new.map(|held| held.bytes).sum()
    }
}

/// About how many bytes a slide takes: its objects, and what it is written as, which counts its words, runs
/// and outlines.
fn bytes_of(slide: &Slide) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(slide.objects.len() * size_of::<sp_model::Object>());
    // (Counting never fails, and a slide has nothing that can't be written.)
    let _ = serde_json::to_writer(&mut count, slide);
    count.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(slides: usize) -> Presentation {
        let words: Vec<String> = (0..slides).map(|n| format!("Line {n}")).collect();
        sp_model::parse_song_text("Tables", &words.join("\n\n"))
    }

    /// How many bytes the songs hold together.
    fn held(songs: &[&KeptSong]) -> usize {
        let mut seen = HashSet::new();
        songs.iter().map(|kept| kept.bytes_beside(&mut seen)).sum()
    }

    #[test]
    fn a_slide_that_stays_as_it_is_is_held_once() {
        let mut song = song(50);
        let first = KeptSong::of(&song, &[]);
        song.groups[0].slides[3].objects[0].set_text("Changed");
        let second = KeptSong::of(&song, &[&first]);
        let shared = |at: usize| Arc::ptr_eq(&first.slides[0][at], &second.slides[0][at]);
        assert_eq!((0..50).filter(|at| !shared(*at)).collect::<Vec<_>>(), [3]);
        assert!(held(&[&first, &second]) < held(&[&first]) + 2 * held(&[&first]) / 50);
        assert!(first.song() != second.song() && second.song() == song);
    }

    /// Two slides of one id, as a damaged file may have, each stay as they are.
    #[test]
    fn slides_of_one_id_stay_apart() {
        let mut song = song(3);
        let id = song.groups[0].slides[0].id;
        song.groups[0].slides[2].id = id;
        let first = KeptSong::of(&song, &[]);
        let second = KeptSong::of(&song, &[&first]);
        assert_eq!((first.song(), second.song()), (song.clone(), song));
        assert_eq!(held(&[&first, &second]), held(&[&first]), "and both are shared");
    }

    #[test]
    fn long_words_in_one_object_are_counted() {
        let mut song = song(1);
        let few = held(&[&KeptSong::of(&song, &[])]);
        song.groups[0].slides[0].objects[0].set_text(&"Amen. ".repeat(100_000));
        assert!(held(&[&KeptSong::of(&song, &[])]) >= few + 590_000);
    }
}
