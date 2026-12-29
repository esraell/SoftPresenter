//! What a diagram's drawing leaves out of its look: the colour of the words, which the diagram's colours
//! give, and the background, which its data has. And a diagram without a drawing ([`boxes`]).

use super::*;

mod boxes;
mod colours;
mod layout;

pub(super) use layout::{DiagramParts, PLAIN, WORDED};

/// The words of a point of a diagram.
pub(super) struct PointWords<'a> {
    pub(super) id: &'a str,
    /// How far under the whole diagram it is: 1 for a main point.
    pub(super) depth: usize,
    /// Which of the main points it is, or is under.
    pub(super) main: usize,
    /// One for each paragraph with words.
    pub(super) lines: Vec<String>,
    /// The size somebody gave the letters of each, in points.
    pub(super) sizes: Vec<Option<f64>>,
}

/// The size given to the letters of a paragraph: that of its first run that has one.
fn given_size(paragraph: Node) -> Option<f64> {
    let runs = children(paragraph, "r").filter_map(|run| child(run, "rPr"));
    runs.filter_map(|look| num(look, "sz")).map(|size| size / 100.0).find(|size| (1.0..=400.0).contains(size))
}

/// The points of a diagram's data with their words, each after the one it is under, in their order.
pub(super) fn diagram_words<'a>(data: &'a Document) -> Vec<PointWords<'a>> {
    let mut points: Vec<(&str, Node)> = Vec::new();
    let mut under: HashMap<&str, Vec<(f64, &str)>> = HashMap::new();
    let listed = data.root_element().children().filter(|n| matches!(n.tag_name().name(), "ptLst" | "cxnLst"));
    for node in listed.flat_map(|list| list.children()) {
        if is(node, "pt") && matches!(node.attribute("type"), None | Some("node" | "asst" | "doc")) {
            points.extend(node.attribute("modelId").map(|id| (id, node)));
        } else if is(node, "cxn")
            && matches!(node.attribute("type"), None | Some("parOf"))
            && let (Some(from), Some(to)) = (node.attribute("srcId"), node.attribute("destId"))
        {
            under.entry(from).or_default().push((num(node, "srcOrd").unwrap_or(0.0), to));
        }
    }
    for below in under.values_mut() {
        below.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let by_id: HashMap<&str, Node> = points.iter().copied().collect();
    let mut words = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut main = 0;
    // From the whole diagram down, then any point that hangs on nothing.
    let (tops, others): (Vec<_>, Vec<_>) = points.iter().partition(|(_, node)| node.attribute("type") == Some("doc"));
    let tops = tops.into_iter().map(|(id, _)| (id, 0)).chain(others.into_iter().map(|(id, _)| (id, 1)));
    for top in tops {
        let mut next = vec![top];
        while let Some((id, depth)) = next.pop() {
            let Some(point) = by_id.get(id).filter(|_| seen.insert(id)) else { continue };
            main += usize::from(depth <= 1);
            let paragraphs = child(*point, "t").into_iter().flat_map(|words| children(words, "p"));
            // (Without this, a size is only what the letters last came out as.)
            let given = child(*point, "prSet").and_then(|set| flag(set, "custT")) == Some(true);
            let size = |paragraph| given_size(paragraph).filter(|_| given);
            let lines = paragraphs.map(|paragraph| (paragraph_words(paragraph), size(paragraph)));
            let (lines, sizes) = lines.filter(|(line, _)| !line.trim().is_empty()).unzip();
            words.push(PointWords { id, depth, main, lines, sizes });
            next.extend(under.get(id).into_iter().flatten().rev().map(|(_, below)| (*below, depth + 1)));
        }
    }
    words
}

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
