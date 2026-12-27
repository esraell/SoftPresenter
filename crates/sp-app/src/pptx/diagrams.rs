//! What a diagram's drawing leaves out of its look: the colour of the words, which the diagram's colours
//! give.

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
}

#[cfg(test)]
mod tests;
