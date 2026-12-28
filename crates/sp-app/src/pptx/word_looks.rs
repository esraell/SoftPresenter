//! The looks single words of a slide can have beside their size, colour and typeface.

use super::*;

impl Level {
    /// Puts on top how words that are a link look: in the theme's colour for links, whatever colour they
    /// were given themselves (unless the link says that theirs holds), and underlined. Here they are
    /// words like the others: a link leads nowhere.
    pub(super) fn follow_link(&mut self, run: Node, colours: &Colours) {
        let Some(link) = child(run, "hlinkClick").filter(|_| is(run, "rPr")) else { return };
        let leads = r_attr(link, "id").is_some_and(|id| !id.is_empty()) || link.attribute("action").is_some();
        if !leads {
            return;
        }
        self.unlinked = Some(self.colour.unwrap_or(Rgba::BLACK));
        self.underline = Some(true);
        let own_colour = children(link, "extLst")
            .flat_map(|list| children(list, "ext"))
            .filter_map(|more| child(more, "hlinkClr"))
            .any(|colour| colour.attribute("val") == Some("tx"));
        if !own_colour && let Some(colour) = colours.named("hlink") {
            (self.colour, self.gradient) = (Some(colour), None);
        }
    }

    /// The looks only words can have, for a run of them. `all_caps`: the whole box is in capitals.
    pub(super) fn word_looks(&self, all_caps: bool) -> sp_model::SpanStyle {
        sp_model::SpanStyle {
            raised: self.raised.filter(|share| *share != 0.0),
            capitals: self.caps.flatten().filter(|_| !all_caps),
            highlight: self.highlight,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests;
