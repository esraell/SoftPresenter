//! What a deck knows of each face: whether its painter thread has the picture, and if not, why and when it is
//! drawn again (`thumbs::small`, as for the window's own small pictures and the pages').

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use sp_render::PaintError;

use super::face::Face;
use crate::thumbs::small::{FAILED_AGAIN, Small, Try, Why};

/// How long a face waits for its picture's file to be read before it is drawn without (a file that isn't there
/// is never read).
const WITHOUT_AFTER: Duration = Duration::from_secs(5);

/// What is to be done for a key that is to show a face.
#[derive(Debug, PartialEq, Eq)]
pub enum Do {
    /// The painter has it, or has it in hand.
    Show,
    /// It is to be drawn: with its picture, or its words alone.
    Draw { picture: bool },
    /// It isn't there and not to be drawn now, but then: the key keeps what it shows.
    Wait(Option<Instant>),
}

struct Known {
    /// (Whether it shows its picture is its look; the painter thread has the drawing itself.)
    small: Small<(), bool, ()>,
    /// It can't be drawn with its picture: its words alone.
    words_alone: bool,
    /// When it is tried with its picture again all the same, the renderer having failed at it.
    whole_again: Option<Instant>,
    in_hand: Option<InHand>,
}

/// A drawing the painter thread has, which says whether it could be read back.
struct InHand {
    drawing: u64,
    /// The files it was painted without: they were being read.
    without: HashSet<String>,
    /// One of them has been read since, or the graphics were set up anew.
    old: bool,
}

/// What a deck does once the painter thread has said how a drawing went.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Went {
    /// The keys with the face are to be given it anew.
    pub anew: bool,
    /// It couldn't be made, for the first time.
    pub news: bool,
}

#[derive(Default)]
pub struct Faces {
    known: HashMap<u64, Known>,
    /// The number of the last drawing.
    drawings: u64,
}

impl Faces {
    pub fn next(&mut self, face: &Face, number: u64, now: Instant) -> Do {
        let known = self.known.entry(number).or_insert_with(|| Known {
            small: Small::new(),
            words_alone: false,
            whole_again: None,
            in_hand: None,
        });
        if known.in_hand.is_some() {
            return Do::Show;
        }
        if known.whole_again.take_if(|at| *at <= now).is_some() {
            known.words_alone = false;
        }
        let look = face.picture.is_some() && !known.words_alone;
        known.small.want((), look, now);
        if known.small.there_as(&look).is_some() {
            Do::Show
        } else if known.small.due(now) {
            Do::Draw { picture: look && !matches!(known.small.why(), Some(Why::Reading { .. })) }
        } else {
            Do::Wait(known.small.tried_again_at())
        }
    }

    pub fn next_try(&self, number: u64) -> Try {
        self.known.get(&number).map_or(Try::First, |known| known.small.next_try())
    }

    /// Its picture's files are being read: it is drawn once they have been, or without it after a while.
    pub fn reading(&mut self, number: u64, files: HashSet<String>, now: Instant) {
        if let Some(known) = self.known.get_mut(&number) {
            known.small.reading(files, Some(now + WITHOUT_AFTER));
        }
    }

    /// It couldn't be painted.
    pub fn not_come(&mut self, number: u64, why: &PaintError, now: Instant) {
        let Some(known) = self.known.get_mut(&number) else { return };
        let refused = !matches!(why, PaintError::NotNow(_));
        if refused && known.small.look() == Some(&true) {
            known.words_alone = true;
            known.whole_again = matches!(why, PaintError::Failed(_)).then(|| now + FAILED_AGAIN);
        } else {
            known.small.not_come(why, now);
        }
    }

    /// It was painted, and is given to the painter thread as this drawing.
    pub fn in_hand(&mut self, number: u64) -> u64 {
        self.drawings += 1;
        if let Some(known) = self.known.get_mut(&number) {
            // (Painted without its picture's file, it is drawn again once that has been read.)
            known.in_hand = Some(InHand { drawing: self.drawings, without: known.small.waited_for(), old: false });
        }
        self.drawings
    }

    /// The painter thread has made its picture of this drawing, or couldn't (`made`). One that couldn't be made
    /// again and again is said once. An answer to anything but the drawing in hand changes nothing.
    pub fn made(&mut self, face: u64, drawing: u64, made: bool, now: Instant) -> Went {
        let Some(known) = self.known.get_mut(&face) else { return Went::default() };
        let Some(hand) = known.in_hand.take_if(|hand| hand.drawing == drawing) else { return Went::default() };
        if made {
            known.small.came((), hand.without, hand.old);
            return Went { anew: hand.old, news: false };
        }
        let news = known.small.why().is_none();
        known.small.not_come(&PaintError::NotNow("it couldn't be read back".to_owned()), now);
        Went { anew: true, news }
    }

    /// A file has been read: the faces drawn without it, to be drawn again.
    pub fn file_read(&mut self, file: &str, now: Instant) -> Vec<u64> {
        let old = |(face, known): (&u64, &mut Known)| {
            if let Some(hand) = &mut known.in_hand {
                hand.old |= hand.without.remove(file);
            }
            known.small.file_read(file, now).then_some(*face)
        };
        self.known.iter_mut().filter_map(old).collect()
    }

    /// The graphics have been set up anew: what couldn't be drawn may be now. Gives the faces that show their
    /// words alone.
    pub fn graphics_anew(&mut self, now: Instant) -> Vec<u64> {
        let mut words = Vec::new();
        for (face, known) in &mut self.known {
            if std::mem::take(&mut known.words_alone) {
                words.push(*face);
            }
            known.whole_again = None;
            known.small.tried_anew(now);
            if let Some(hand) = &mut known.in_hand {
                hand.old = true;
            }
        }
        words
    }

    /// The faces that show their words alone and are to be tried with their picture again now, and when the
    /// next is.
    pub fn tried_whole(&self, now: Instant) -> (Vec<u64>, Option<Instant>) {
        let waiting = self.known.iter().filter(|(_, known)| known.in_hand.is_none());
        let (mut due, mut next) = (Vec::new(), None::<Instant>);
        for (face, at) in waiting.filter_map(|(face, known)| Some((*face, known.whole_again?))) {
            if at <= now {
                due.push(face);
            } else {
                next = Some(next.map_or(at, |next| next.min(at)));
            }
        }
        (due, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(picture: Option<&str>) -> Face {
        Face { label: "Clear".to_owned(), picture: picture.map(str::to_owned), ..Face::default() }
    }

    /// A face there is no time for is tried again and again, less and less often, never given up and never without its
    /// picture: the key already does the new face's action.
    #[test]
    fn a_face_the_graphics_have_no_time_for_is_never_given_up() {
        let (mut faces, face, mut now) = (Faces::default(), face(Some("logo.png")), Instant::now());
        for tried in 0..40 {
            assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: true }, "try {tried}");
            if tried % 2 == 0 {
                faces.not_come(1, &PaintError::NotNow("slow".to_owned()), now);
            } else {
                let drawing = faces.in_hand(1);
                assert_eq!(faces.next(&face, 1, now), Do::Show, "the painter has it in hand");
                assert!(faces.made(1, drawing, false, now).anew);
            }
            let Do::Wait(Some(again)) = faces.next(&face, 1, now) else { panic!("it waits") };
            assert!(again > now && again <= now + Duration::from_secs(5));
            now = again;
        }
        let drawing = faces.in_hand(1);
        assert_eq!(faces.made(1, drawing, true, now), Went::default());
        assert_eq!(faces.next(&face, 1, now), Do::Show);
    }

    /// With too much in its picture, a key shows its words alone; and stays as it is when those can't be
    /// drawn either. Nothing is tried again and again.
    #[test]
    fn a_face_that_cannot_be_drawn_shows_its_words_alone() {
        let (mut faces, face, now) = (Faces::default(), face(Some("huge.png")), Instant::now());
        assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: true });
        faces.not_come(1, &PaintError::TooHeavy, now);
        assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: false });
        faces.not_come(1, &PaintError::TooHeavy, now);
        assert_eq!(faces.next(&face, 1, now), Do::Wait(None));
        faces.graphics_anew(now);
        assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: true });
    }

    /// One the renderer failed at shows its words, and is tried whole a minute later, as everywhere; when that
    /// fails again its words are still there.
    #[test]
    fn a_face_the_renderer_failed_at_is_tried_whole_a_minute_later() {
        let (mut faces, face, now) = (Faces::default(), face(Some("logo.png")), Instant::now());
        let failed = PaintError::Failed("odd".to_owned());
        assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: true });
        faces.not_come(1, &failed, now);
        assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: false });
        let drawing = faces.in_hand(1);
        faces.made(1, drawing, true, now);
        assert_eq!(faces.next(&face, 1, now), Do::Show);
        let later = now + FAILED_AGAIN;
        assert_eq!(faces.tried_whole(now), (vec![], Some(later)));
        assert_eq!(faces.tried_whole(later), (vec![1], None));
        assert_eq!(faces.next(&face, 1, later), Do::Draw { picture: true });
        faces.not_come(1, &failed, later);
        assert_eq!(faces.next(&face, 1, later), Do::Show, "its words are there");
        assert_eq!(faces.next(&face, 1, later + FAILED_AGAIN), Do::Draw { picture: true });
        let drawing = faces.in_hand(1);
        faces.made(1, drawing, true, later);
        assert_eq!(faces.next(&face, 1, later), Do::Show);
        assert_eq!(faces.tried_whole(later + FAILED_AGAIN), (vec![], None));
    }

    /// The painter's word is of the drawing it was given: one of another drawing says nothing of the face, and
    /// the face is what it was painted as, whatever was read or set up anew since.
    #[test]
    fn a_drawing_is_what_it_was_painted_as() {
        let (mut faces, face, now) = (Faces::default(), face(Some("logo.png")), Instant::now());
        faces.next(&face, 1, now);
        faces.reading(1, HashSet::from(["logo.png".to_owned()]), now);
        let now = now + WITHOUT_AFTER;
        assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: false });
        let first = faces.in_hand(1);
        faces.file_read("logo.png", now);
        assert_eq!(faces.next(&face, 1, now), Do::Show);
        assert_eq!(faces.made(1, first, true, now), Went { anew: true, news: false }, "the logo isn't on it");
        assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: true });
        let second = faces.in_hand(1);
        for made in [true, false] {
            assert_eq!(faces.made(1, first, made, now), Went::default());
        }
        faces.graphics_anew(now);
        assert_eq!(faces.made(1, second, false, now), Went { anew: true, news: true }, "it was still in hand");
        assert!(matches!(faces.next(&face, 1, now), Do::Wait(Some(_))));
    }

    /// A picture whose file is slow to be read isn't waited for forever, and shows once it is there.
    #[test]
    fn a_face_is_drawn_without_a_file_that_does_not_come_and_again_once_it_has() {
        let (mut faces, face, now) = (Faces::default(), face(Some("logo.png")), Instant::now());
        assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: true });
        faces.reading(1, HashSet::from(["logo.png".to_owned()]), now);
        let later = now + WITHOUT_AFTER;
        assert_eq!(faces.next(&face, 1, now), Do::Wait(Some(later)));
        assert_eq!(faces.next(&face, 1, later), Do::Draw { picture: false });
        let drawing = faces.in_hand(1);
        assert_eq!(faces.made(1, drawing, true, later), Went::default());
        assert_eq!(faces.next(&face, 1, later), Do::Show);
        assert_eq!(faces.file_read("logo.png", later), [1]);
        assert_eq!(faces.next(&face, 1, later), Do::Draw { picture: true });
        // Read in time, it is drawn at once.
        faces.reading(1, HashSet::from(["logo.png".to_owned()]), later);
        faces.file_read("logo.png", later);
        assert_eq!(faces.next(&face, 1, later), Do::Draw { picture: true });
    }
}
