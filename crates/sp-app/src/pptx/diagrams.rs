//! What a diagram's drawing leaves out of its look: the colour of the words, which the diagram's colours
//! give, and the background, which its data has.

use super::*;

impl SlideCx<'_, '_> {
    /// The colour of the words in each shape of a diagram's drawing, by the shape's id. The drawing's own
    /// style says light, whatever the shape is filled with; the diagram's data names each shape's part in
    /// it, and the diagram's colours say what words such a part has. Where they name none (an empty list),
    /// the drawing's own stands.
    pub(super) fn diagram_word_colours(&self, data: &Document, colours: &Document) -> HashMap<String, Rgba> {
        // (Every such list seen holds one colour or none.)
        let named: HashMap<&str, Rgba> = children(colours.root_element(), "styleLbl")
            .filter_map(|part| Some((part.attribute("name")?, self.colours().inside(child(part, "txFillClrLst")?)?)))
            .collect();
        let points = children(data.root_element(), "ptLst").flat_map(|list| children(list, "pt"));
        let mut of_shapes = HashMap::new();
        for point in points {
            let part = child(point, "prSet").and_then(|set| set.attribute("presStyleLbl"));
            let (Some(id), Some(colour)) = (point.attribute("modelId"), part.and_then(|part| named.get(part))) else {
                continue;
            };
            if !self.reader.counts.add(|now| &mut now.text, id.len()) {
                break;
            }
            of_shapes.insert(id.to_owned(), *colour);
        }
        of_shapes
    }

    /// Puts the background of a diagram on the slide, if it has one: over its whole box, whatever its
    /// shapes take of it. `path` is the part the data is in, whose links a picture's name is one of.
    pub(super) fn diagram_background(&mut self, data: &Document, path: &str, name: &str, frame: SlideRect) {
        let filled = child(data.root_element(), "bg").and_then(|bg| read_fill(bg, &self.colours()));
        let mut object = base_object(name, frame);
        match filled {
            None | Some(Fill::None) => return,
            Some(Fill::Solid(colour)) => object.fill = Some(colour),
            Some(Fill::Gradient(from, gradient)) => (object.fill, object.gradient) = (Some(from), Some(gradient)),
            Some(Fill::Picture(id, shown)) => {
                let links = self.reader.rels(path);
                match links.get(&id).and_then(|(_, picture)| self.picture_object(name, frame, picture, shown)) {
                    Some(picture) => object = picture,
                    None => {
                        self.flag(t("notices.pptx.background_unread", "a background picture couldn't be read"));
                        return;
                    }
                }
            }
        }
        self.put(object);
    }
}

#[cfg(test)]
mod tests;
