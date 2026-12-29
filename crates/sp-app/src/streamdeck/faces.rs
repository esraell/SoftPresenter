//! What a deck knows of each face: whether its painter thread has the picture, and if not, why and when it is
//! drawn again (`thumbs::small`, as for the window's own small pictures and the pages').

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use sp_render::PaintError;

use super::face::Face;
use crate::thumbs::small::{Small, Why};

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
    /// Drawn and with the painter thread, which says whether it could be read back.
    in_hand: bool,
}

#[derive(Default)]
pub struct Faces(HashMap<u64, Known>);

impl Faces {
    pub fn next(&mut self, face: &Face, number: u64, now: Instant) -> Do {
        let known =
            self.0.entry(number).or_insert_with(|| Known { small: Small::new(), words_alone: false, in_hand: false });
        let look = face.picture.is_some() && !known.words_alone;
        known.small.want((), look, now);
        if known.in_hand || known.small.there_as(&look).is_some() {
            Do::Show
        } else if known.small.due(now) {
            Do::Draw { picture: look && !matches!(known.small.why(), Some(Why::Reading { .. })) }
        } else {
            Do::Wait(known.small.tried_again_at())
        }
    }

    /// Its picture's files are being read: it is drawn once they have been, or without it after a while.
    pub fn reading(&mut self, number: u64, files: HashSet<String>, now: Instant) {
        if let Some(known) = self.0.get_mut(&number) {
            known.small.reading(files, Some(now + WITHOUT_AFTER));
        }
    }

    /// It couldn't be painted.
    pub fn not_come(&mut self, number: u64, why: &PaintError, now: Instant) {
        let Some(known) = self.0.get_mut(&number) else { return };
        let refused = !matches!(why, PaintError::NotNow(_));
        if refused && known.small.look() == Some(&true) {
            known.words_alone = true;
        } else {
            known.small.not_come(why, now);
        }
    }

    /// It was painted and given to the painter thread.
    pub fn in_hand(&mut self, number: u64) {
        if let Some(known) = self.0.get_mut(&number) {
            known.in_hand = true;
        }
    }

    /// The painter thread has made its picture for the key, or couldn't (`made`). Says whether that is news: a
    /// face that couldn't be made again and again is said once.
    pub fn made(&mut self, face: u64, made: bool, now: Instant) -> bool {
        let Some(known) = self.0.get_mut(&face).filter(|known| known.in_hand) else { return false };
        known.in_hand = false;
        let first = known.small.why().is_none();
        if made {
            // (Drawn without its picture's file, it is drawn again once that has been read.)
            let without = known.small.waited_for();
            known.small.came((), without, false);
        } else {
            known.small.not_come(&PaintError::NotNow("it couldn't be read back".to_owned()), now);
        }
        first
    }

    /// A file has been read: the faces drawn without it, to be drawn again.
    pub fn file_read(&mut self, file: &str, now: Instant) -> Vec<u64> {
        self.0.iter_mut().filter_map(|(face, known)| known.small.file_read(file, now).then_some(*face)).collect()
    }

    /// The graphics have been set up anew: what couldn't be drawn may be now.
    pub fn graphics_anew(&mut self, now: Instant) {
        for known in self.0.values_mut() {
            known.words_alone = false;
            known.small.tried_anew(now);
        }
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
                faces.in_hand(1);
                assert_eq!(faces.next(&face, 1, now), Do::Show, "the painter has it in hand");
                faces.made(1, false, now);
            }
            let Do::Wait(Some(again)) = faces.next(&face, 1, now) else { panic!("it waits") };
            assert!(again > now && again <= now + Duration::from_secs(5));
            now = again;
        }
        faces.in_hand(1);
        faces.made(1, true, now);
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

    /// A picture whose file is slow to be read isn't waited for forever, and shows once it is there.
    #[test]
    fn a_face_is_drawn_without_a_file_that_does_not_come_and_again_once_it_has() {
        let (mut faces, face, now) = (Faces::default(), face(Some("logo.png")), Instant::now());
        assert_eq!(faces.next(&face, 1, now), Do::Draw { picture: true });
        faces.reading(1, HashSet::from(["logo.png".to_owned()]), now);
        let later = now + WITHOUT_AFTER;
        assert_eq!(faces.next(&face, 1, now), Do::Wait(Some(later)));
        assert_eq!(faces.next(&face, 1, later), Do::Draw { picture: false });
        faces.in_hand(1);
        faces.made(1, true, later);
        assert_eq!(faces.next(&face, 1, later), Do::Show);
        assert_eq!(faces.file_read("logo.png", later), [1]);
        assert_eq!(faces.next(&face, 1, later), Do::Draw { picture: true });
        // Read in time, it is drawn at once.
        faces.reading(1, HashSet::from(["logo.png".to_owned()]), later);
        faces.file_read("logo.png", later);
        assert_eq!(faces.next(&face, 1, later), Do::Draw { picture: true });
    }
}
