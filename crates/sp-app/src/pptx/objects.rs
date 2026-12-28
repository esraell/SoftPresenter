//! The picture a file keeps of an embedded object (a sheet, a document, a drawing of another
//! program): what a presentation shows of it until somebody opens the object, so it is what comes in.
//! The object itself is never read.
//!
//! Newer files keep it as a picture inside the object's own element. Older ones name it only in a
//! drawing of an older kind (VML) beside the slide, by the id of a shape there.

use sp_model::bounded_zip::read_entry;

use super::*;

/// How much of older drawings is read in one deck.
const MOST_DRAWINGS: usize = 64 * 1024 * 1024;

/// Adds a deck's older drawings to its parts, once those are read. They only name pictures: one that is
/// damaged or too large is passed over, and the deck comes in without it.
pub(super) fn add_drawings(package: &mut Package, deck: &[u8], stop: &dyn Fn() -> bool) {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(deck)) else { return };
    let mut left = MOST_DRAWINGS;
    for at in 0..zip.len() {
        let Ok(name) = zip.by_index_raw(at).map(|entry| sp_model::zip_entry_name(entry.name_raw())) else { continue };
        let name = name.to_ascii_lowercase();
        if !name.starts_with("ppt/drawings/") || !name.ends_with(".vml") {
            continue;
        }
        if stop() || left == 0 {
            return;
        }
        let most = LARGEST_PART.min(left);
        let read = read_entry(&mut zip, at, most as u64);
        // (One that can't be read may have been unpacked to its end.)
        left -= read.as_ref().map_or(most, Vec::len);
        if let Ok(read) = read {
            package.xml.insert(name, letters_of(&read));
        }
    }
}

/// The picture a shape of an older drawing shows.
struct Drawn {
    path: String,
    /// It has nothing around, behind or done to it that wouldn't come in.
    plain: bool,
}

/// The pictures of one older drawing, by the ids of its shapes.
#[derive(Default)]
pub(super) struct Drawing(HashMap<String, Drawn>);

/// An attribute that says yes or no, with what it is when it isn't there.
fn says(node: Node, name: &str) -> Option<bool> {
    node.attribute(name).map(|value| !matches!(value.trim(), "f" | "false" | "0"))
}

impl Drawing {
    fn of(document: &Document, rels: &Rels, counts: &Counts) -> Drawing {
        let mut kinds = HashMap::new();
        for kind in document.descendants().filter(|n| is(*n, "shapetype")) {
            kinds.entry(kind.attribute("id").unwrap_or_default()).or_insert(kind);
        }
        let mut drawing = Drawing::default();
        for shape in document.descendants().filter(|n| is(*n, "shape")) {
            // (One with a name of its own as its id has the number the slide asks for beside it.)
            let number = shape.attributes().find(|a| a.name() == "spid").map(|a| a.value());
            let id = number.or_else(|| shape.attribute("id")).filter(|id| id.len() <= LONGEST_ID);
            let Some(id) = id else { continue };
            let Some(image) = child(shape, "imagedata") else { continue };
            let named = image.attributes().find(|a| a.name() == "relid").and_then(|a| rels.get(a.value()));
            // (One cut to a part of itself would come in squeezed.)
            let cut = image.attributes().any(|a| a.name().starts_with("crop"));
            let Some((_, path)) = named.filter(|_| !cut) else { continue };
            if !counts.add(|now| &mut now.text, id.len() + path.len()) {
                break;
            }
            let kind = shape.attribute("type").and_then(|kind| kinds.get(kind.trim_start_matches('#')));
            // A shape is filled and has a line, unless it or its kind says otherwise.
            let has = |name| says(shape, name).or_else(|| says(*kind?, name)).unwrap_or(true);
            let changed = ["gain", "blacklevel", "gamma", "grayscale", "bilevel", "chromakey"];
            let shadow = child(shape, "shadow").is_some_and(|shadow| says(shadow, "on") == Some(true));
            let style = shape.attribute("style").unwrap_or_default();
            let plain = !has("filled")
                && !has("stroked")
                && !shadow
                && !style.contains("rotation")
                && !style.contains("flip")
                && !changed.iter().any(|name| image.has_attribute(*name));
            drawing.0.entry(id.to_owned()).or_insert(Drawn { path: path.clone(), plain });
        }
        drawing
    }
}

impl Reader<'_> {
    /// An older drawing's pictures, read once however many objects ask for them.
    fn drawing(&self, part: &str) -> Rc<Drawing> {
        if let Some(found) = self.drawings.borrow().get(part) {
            return found.clone();
        }
        let document = self.doc(part);
        let made = document.map(|document| Drawing::of(&document, &self.rels(part), self.counts));
        let made = Rc::new(made.unwrap_or_default());
        self.drawings.borrow_mut().insert(part.to_owned(), made.clone());
        made
    }
}

impl SlideCx<'_, '_> {
    /// Puts an embedded object on the slide as the picture the file keeps of it. False when there is
    /// none that can be read, and nothing is put.
    pub(super) fn kept_picture(&mut self, frame: Node, boxed: [f64; 4], parts: &Parts, place: Place) -> bool {
        let Some(object) = frame.descendants().find(|n| is(*n, "oleObj")) else { return false };
        match frame.descendants().find(|n| is(*n, "pic")) {
            Some(picture) => self.picture_inside(frame, picture, boxed, parts, place),
            None => self.picture_beside(frame, object, boxed, parts, place),
        }
    }

    /// The picture inside the object's element, which is one like any other on the slide.
    fn picture_inside(&mut self, frame: Node, picture: Node, boxed: [f64; 4], parts: &Parts, place: Place) -> bool {
        // (Where the two don't say the same place, or it lies on more than a colour, it comes in marked.)
        let on = |name| child(picture, "spPr").is_some_and(|own| child(own, name).is_some());
        let faint = child(picture, "blipFill").is_some_and(|fill| shown(fill, &self.colours()).opacity < 1.0);
        let on_colour = on("solidFill") || on("gradFill");
        if on("blipFill") || on("pattFill") || (on_colour && faint) || xfrm_of(picture).and_then(box_of) != Some(boxed)
        {
            return false;
        }
        let from = self.objects.len();
        let before = std::mem::take(&mut self.flags);
        self.pic(picture, parts, place, false);
        let said = std::mem::replace(&mut self.flags, before);
        let Some(object) = self.objects.get_mut(from) else { return false };
        object.name = name_of(frame);
        for why in said {
            self.flag(&why);
        }
        true
    }

    /// The picture an older drawing beside the slide has for the object.
    fn picture_beside(&mut self, frame: Node, object: Node, boxed: [f64; 4], parts: &Parts, place: Place) -> bool {
        let Some(id) = object.attribute("spid") else { return false };
        // (One slide has one of them; with more, always in the same order.)
        let mut named: Vec<&String> =
            parts.rels.values().filter(|(kind, _)| kind == "vmlDrawing").map(|(_, part)| part).collect();
        named.sort_unstable();
        named.dedup();
        let Some(drawing) =
            named.into_iter().map(|part| self.reader.drawing(part)).find(|drawing| drawing.0.contains_key(id))
        else {
            return false;
        };
        let Some(drawn) = drawing.0.get(id) else { return false };
        let rect = self.geometry.rect(place.apply(boxed));
        let Some(picture) = self.picture_object(&name_of(frame), rect, &drawn.path, WHOLE) else { return false };
        self.put(picture);
        if !drawn.plain {
            self.flag(&came_in_as_picture("an embedded object"));
        }
        true
    }
}
