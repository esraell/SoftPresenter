//! Small pictures that stand before lines in place of a dot (`buBlip`). They come in with the line's own
//! look ([`sp_model::MarkPicture`]). One that can't be read leaves the line its dot, and the slide is named.

use sp_model::MarkPicture;
use sp_model::mark_picture::{MOST_LETTERS_TOGETHER, MOST_SIDE};

use super::*;

/// The longest sides one is tried at, until it is as short as it may be when it is saved.
const SIDES: [u32; 5] = [MOST_SIDE, 64, 48, 32, 16];

impl Reader<'_> {
    /// The picture of this part, small; read once however many lines have it.
    fn sign(&self, path: &str) -> Option<MarkPicture> {
        if let Some(found) = self.signs.borrow().get(path) {
            return found.clone();
        }
        let made = self.package.media.get(path).and_then(|bytes| self.small(bytes));
        self.signs.borrow_mut().insert(path.to_owned(), made.clone());
        made
    }

    fn small(&self, bytes: &[u8]) -> Option<MarkPicture> {
        let bounds = Bounds { pixels: crate::deck::MOST_PIXELS, ..Bounds::default() };
        // (One too large isn't unpacked.)
        let (wide, high) = stored_size(std::io::Cursor::new(bytes), &bounds).ok()?;
        let dots = (wide as usize * high as usize).div_ceil(1_000);
        if !self.counts.add(|now| &mut now.cut, 1) || !self.counts.add(|now| &mut now.unpacked, dots) {
            return None;
        }
        let whole = crate::picture_reading::pixels(std::io::Cursor::new(bytes), 0, Way::Stored, &bounds).ok()?;
        SIDES.into_iter().find_map(|side| {
            let small = if whole.width().max(whole.height()) > side {
                whole.resize(side, side, image::imageops::FilterType::Triangle).into_rgba8()
            } else {
                whole.to_rgba8()
            };
            MarkPicture::new(small.width(), small.height(), &small)
        })
    }
}

impl SlideCx<'_, '_> {
    /// The picture a paragraph has as its dot. Its id is one of the part that names it: the slide's, or
    /// that of the layout or master whose list the paragraph follows.
    pub(super) fn sign_picture(&self, level: &Level, parts: &Parts) -> Option<MarkPicture> {
        let (id, of) = level.sign_blip.as_ref().filter(|_| level.bullet == Some(Bullet::Dots))?;
        // (The deck's own list has no links here.)
        if parts.default_style.is_some_and(|style| part_id(style.document()) == *of) {
            return None;
        }
        let named_in = [parts.layout, parts.master]
            .into_iter()
            .flatten()
            .find(|base| base.document.as_ref().is_some_and(|document| part_id(document) == *of));
        let (_, path) = named_in.map_or(parts.rels, |base| &base.rels).get(id)?;
        self.reader.sign(path)
    }

    /// Counts the pictures before a box's lines. Where a slide would have too many, the box has dots, and
    /// this is false.
    pub(super) fn count_sign_pictures(&self, paragraphs: &mut [ParagraphStyle]) -> bool {
        let pictures = paragraphs.iter().filter_map(|own| own.marker_picture.as_ref());
        let letters: usize = pictures.map(|picture| picture.saved().len()).sum();
        let on_slide = self.sign_letters.get() + letters;
        if letters == 0 {
            return true;
        }
        if on_slide <= MOST_LETTERS_TOGETHER && self.reader.counts.add(|now| &mut now.text, letters) {
            self.sign_letters.set(on_slide);
            return true;
        }
        paragraphs.iter_mut().for_each(|own| own.marker_picture = None);
        false
    }
}
