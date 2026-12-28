//! Old Windows pictures in a deck: WMF and EMF ([`sp_model::metafile`]). One is read from the file when a
//! slide shows it, not with the other pictures, so that one too large costs its slide a picture and not
//! the deck; and it is a PNG from then on. One that can't be drawn whole is none, and says in the log why.

use std::io::Cursor;

use super::*;

/// How large one of this shape is drawn: its longer side as wide as a slide on most screens.
fn size_of(shape: f64) -> [u32; 2] {
    const LONGER: f64 = 1920.0;
    let (wide, high) = if shape >= 1.0 { (LONGER, LONGER / shape) } else { (LONGER * shape, LONGER) };
    [wide, high].map(|side| (side.round() as u32).max(1))
}

impl Reader<'_> {
    /// An old picture as one the app reads, and its ending.
    pub(super) fn metafile(&self, path: &str) -> Option<(Vec<u8>, &'static str)> {
        if !self.counts.add(|now| &mut now.cut, 1) {
            return None;
        }
        let bytes = self.unpacked(path)?;
        // (Some are another picture under this name.)
        let named = match image::guess_format(&bytes) {
            Ok(image::ImageFormat::Png) => Some("png"),
            Ok(image::ImageFormat::Jpeg) => Some("jpg"),
            Ok(image::ImageFormat::Gif) => Some("gif"),
            _ => None,
        };
        if let Some(ending) = named {
            return Some((bytes, ending));
        }
        let drawing = match sp_model::metafile::read(&bytes, self.counts.stop)? {
            Ok(drawing) => drawing,
            Err(refused) => {
                crate::applog::event("slides", &format!("An old picture isn't drawn: {refused}"));
                return None;
            }
        };
        // (One that is a bitmap and nothing else keeps its own dots.)
        let one = drawing.one_bitmap();
        let [wide, high] = one.map_or_else(|| size_of(drawing.shape), |bitmap| [bitmap.width, bitmap.height]);
        let dots = (wide as usize * high as usize).div_ceil(1_000);
        if !self.counts.add(|now| &mut now.unpacked, dots * (1 + drawing.work as usize)) {
            return None;
        }
        let mut painter = sp_render::ProcessorPainter::new();
        let dots = match one {
            Some(bitmap) => &bitmap.dots[..],
            None => {
                let scene = sp_render::draw_old_picture(&mut sp_render::Fonts::new(), &drawing, wide, high)?;
                let painted = painter.paint(&scene, wide, high, true, &[]);
                painted
                    .inspect_err(|why| crate::applog::event("slides", &format!("An old picture isn't drawn: {why:?}")))
                    .ok()?
            }
        };
        let png = drawn::png_of(dots, [wide, high])?;
        self.counts.add(|now| &mut now.cut_size, png.len()).then_some((png, "png"))
    }

    /// The bytes of a part that wasn't read with the others.
    fn unpacked(&self, path: &str) -> Option<Vec<u8>> {
        let mut parts = self.parts.borrow_mut();
        if parts.is_none() {
            *parts = Some(Parts::of(self.zip)?);
        }
        let Parts { zip, at } = parts.as_mut()?;
        let at = *at.get(path)?;
        let bytes = sp_model::bounded_zip::read_entry(zip, at, sp_model::metafile::LARGEST as u64).ok()?;
        // (Counted as a picture's dots are, four bytes for each.)
        self.counts.add(|now| &mut now.unpacked, bytes.len().div_ceil(4_000)).then_some(bytes)
    }
}

/// The parts of a file by their names, in small letters, and where each is.
pub(super) struct Parts<'p> {
    zip: zip::ZipArchive<Cursor<&'p [u8]>>,
    at: HashMap<String, usize>,
}

impl<'p> Parts<'p> {
    fn of(file: &'p [u8]) -> Option<Parts<'p>> {
        let mut zip = zip::ZipArchive::new(Cursor::new(file)).ok()?;
        let mut all = HashMap::new();
        for at in 0..zip.len() {
            let Ok(entry) = zip.by_index_raw(at) else { continue };
            // (Of two of one name, the first.)
            all.entry(sp_model::zip_entry_name(entry.name_raw()).to_ascii_lowercase()).or_insert(at);
        }
        Some(Parts { zip, at: all })
    }
}
