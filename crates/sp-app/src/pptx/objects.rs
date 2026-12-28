//! The picture a file keeps of an embedded object (a sheet, a document, a drawing of another
//! program): what a presentation shows of it until somebody opens the object, so it is what comes in.
//! The object itself is never read.
//!
//! Newer files keep it as a picture inside the object's own element. Older ones name it only in a
//! drawing of an older kind (VML) beside the slide, by the id of a shape there.

use super::*;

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
            let Some(id) = shape.attribute("id").filter(|id| id.len() <= LONGEST_ID) else { continue };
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
        // (Where the two don't say the same place, or it lies on a colour, it comes in marked.)
        let own = child(picture, "spPr");
        let filled = own.is_some_and(|own| {
            own.children().any(|n| matches!(n.tag_name().name(), "solidFill" | "gradFill" | "blipFill" | "pattFill"))
        });
        if filled || xfrm_of(picture).and_then(box_of) != Some(boxed) {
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
        let Some(drawing) = related(parts.rels, "vmlDrawing").map(|part| self.reader.drawing(&part)) else {
            return false;
        };
        let Some(drawn) = object.attribute("spid").and_then(|id| drawing.0.get(id)) else { return false };
        let rect = self.geometry.rect(place.apply(boxed));
        let Some(picture) = self.picture_object(&name_of(frame), rect, &drawn.path, WHOLE) else { return false };
        self.put(picture);
        if !drawn.plain {
            self.flag(&came_in_as_picture("an embedded object"));
        }
        true
    }
}
