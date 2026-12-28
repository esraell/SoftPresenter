//! The pictures of a deck, whatever kind of file they are: as they are in it, or drawn here where the
//! screens can't show their kind (an SVG, [`super::svg`]; an old Windows picture, [`super::metafiles`]).

use super::*;

/// The most bytes of pictures made here kept to be used again while a deck is read; past it they are made
/// anew.
const MOST_KEPT: usize = 64 * 1024 * 1024;

/// A picture made from a file, with the ending it has now; `None` for one that can't be.
pub(super) type Made = Option<(Rc<Vec<u8>>, &'static str)>;

/// The bytes of a picture of the deck, as one the app reads.
pub(super) enum Media<'p> {
    /// As it is in the file.
    There(&'p [u8]),
    Made(Rc<Vec<u8>>),
}

impl std::ops::Deref for Media<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Media::There(bytes) => bytes,
            Media::Made(bytes) => bytes,
        }
    }
}

/// The pictures made, by the part of each.
#[derive(Default)]
pub(super) struct Pictures {
    made: HashMap<String, Made>,
    size: usize,
}

impl Pictures {
    pub(super) fn keep(&mut self, path: &str, picture: Made) {
        let more = picture.as_ref().map_or(0, |(bytes, _)| bytes.len());
        if self.size + more > MOST_KEPT {
            self.made.retain(|_, picture| picture.is_none());
            self.size = 0;
        }
        self.size += more;
        self.made.insert(path.to_owned(), picture);
    }

    pub(super) fn of(&self, path: &str) -> Option<Made> {
        self.made.get(path).cloned()
    }
}

impl<'p> Reader<'p> {
    /// The picture of this part, and the ending of its kind of file.
    pub(super) fn media(&self, path: &str) -> Option<(Media<'p>, String)> {
        let ending = path.rsplit('.').next().unwrap_or("png").to_ascii_lowercase();
        let bytes = self.package.media.get(path);
        let old = matches!(&ending[..], "wmf" | "emf");
        if !old && ending != "svg" {
            return Some((Media::There(bytes?), ending));
        }
        let found = self.made.borrow().of(path);
        let made = found.unwrap_or_else(|| {
            let made = if old { self.metafile(path) } else { bytes.and_then(|bytes| self.icon(bytes)) };
            let made = made.map(|(bytes, ending)| (Rc::new(bytes), ending));
            self.made.borrow_mut().keep(path, made.clone());
            made
        });
        made.map(|(bytes, ending)| (Media::Made(bytes), ending.to_owned()))
    }
}

/// These dots (red, green, blue and how solid) as a PNG.
pub(super) fn png_of(dots: &[u8], [wide, high]: [u32; 2]) -> Option<Vec<u8>> {
    let mut png = std::io::Cursor::new(Vec::new());
    let colours = image::ExtendedColorType::Rgba8;
    image::write_buffer_with_format(&mut png, dots, wide, high, colours, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}
