//! What the readers of other programs' song files share: the count of what a file holds that
//! doesn't come across, XML read within limits, and a line or a name made safe to show.

use crate::Reason;
use crate::carried::{LeftBehind, LeftKind};

/// The name of a song's part in the language the app speaks: `"verse"` and its number give
/// "Verse 2". The kinds are `verse`, `chorus`, `bridge`, `prechorus`, `ending`, `intro`, `outro`
/// and `tag`.
pub type PartNames<'a> = &'a dyn Fn(&'static str, Option<u32>) -> String;

/// The most slides one song gives.
pub(crate) const MOST_SLIDES: usize = 2_000;
/// The most text one song gives, in bytes. A slide can be used by many parts, so it is added up
/// before the slides are made.
pub(crate) const MOST_TEXT: usize = 4 * 1024 * 1024;
/// The most parts an order of singing has.
pub(crate) const MOST_IN_ORDER: usize = 2_000;

/// The most names kept with a kind that is left behind, and the most letters of one.
const NAMES: usize = 5;
const LONGEST_NAME: usize = 60;

/// Counts what a file holds that doesn't come across, by kind.
#[derive(Default)]
pub(crate) struct Tally(Vec<LeftBehind>);

impl Tally {
    pub fn add(&mut self, kind: LeftKind, count: usize) {
        if count > 0 {
            self.of(kind).count += count;
        }
    }

    /// One more of a kind, with a name a person would look for it by.
    pub fn named(&mut self, kind: LeftKind, name: &str) {
        let left = self.of(kind);
        left.count += 1;
        let name = short_name(name);
        if left.names.len() < NAMES && !name.is_empty() && !left.names.contains(&name) {
            left.names.push(name);
        }
    }

    fn of(&mut self, kind: LeftKind) -> &mut LeftBehind {
        let at = self.0.iter().position(|left| left.kind == kind).unwrap_or(self.0.len());
        if at == self.0.len() {
            self.0.push(LeftBehind { kind, count: 0, names: Vec::new() });
        }
        &mut self.0[at]
    }

    /// The kinds counted, in the order the report has them.
    pub fn done(mut self) -> Vec<LeftBehind> {
        self.0.sort_by_key(|left| left.kind);
        self.0
    }
}

/// Text as one tidy line: breaks and other signs that aren't letters as spaces, one at a time.
pub(crate) fn one_line(text: &str) -> String {
    let spaced: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A name on one line, no longer than a name is.
pub(crate) fn short_name(name: &str) -> String {
    // (Only so much of it is looked at: a file may give a name of megabytes.)
    let start: String = name.trim_start().chars().take(LONGEST_NAME * 4).collect();
    one_line(&start).chars().take(LONGEST_NAME).collect::<String>().trim_end().to_owned()
}

/// The last part of a path of any system.
pub(crate) fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The most nodes (elements and pieces of text), namespace declarations and attributes a song's
/// XML has. The last two are counted before it is read: the time the XML reader takes grows with
/// their square.
const MOST_NODES: u32 = 100_000;
const MOST_NAMESPACES: usize = 64;
const MOST_ATTRIBUTES: usize = 10_000;

/// A song's XML, within limits. A document type is refused, so no entity of its own is expanded
/// and nothing is fetched.
pub(crate) fn song_xml(text: &str) -> Result<roxmltree::Document<'_>, Reason> {
    if text.matches("xmlns").count() > MOST_NAMESPACES
        || text.bytes().filter(|byte| *byte == b'=').count() > MOST_ATTRIBUTES
    {
        return Err(Reason::DocumentTooLarge);
    }
    let options =
        roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: MOST_NODES, ..roxmltree::ParsingOptions::default() };
    roxmltree::Document::parse_with_options(text, options).map_err(|error| match error {
        roxmltree::Error::NodesLimitReached => Reason::DocumentTooLarge,
        _ => Reason::DocumentDamaged,
    })
}

/// All the text in an element, its descendants' too, in order. Walked without recursion.
pub(crate) fn text_in(node: roxmltree::Node) -> String {
    node.descendants().filter(|inside| inside.is_text()).filter_map(|text| text.text()).collect()
}

/// Whether an element holds anything: words, elements or attributes.
pub(crate) fn holds_something(node: roxmltree::Node) -> bool {
    node.attributes().next().is_some()
        || node.children().any(|child| child.is_element() || child.text().is_some_and(|text| !text.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_counted_once_with_its_first_names() {
        let mut tally = Tally::default();
        tally.add(LeftKind::Unknown, 0);
        assert!(tally.0.is_empty(), "nothing is no kind");
        for name in ["one", "two", "two", "", "three\nlines", "four", "five", "six"] {
            tally.named(LeftKind::Unknown, name);
        }
        tally.add(LeftKind::Chords, 3);
        let names = ["one", "two", "three lines", "four", "five"].map(str::to_owned).to_vec();
        assert_eq!(
            tally.done(),
            [
                LeftBehind { kind: LeftKind::Chords, count: 3, names: Vec::new() },
                LeftBehind { kind: LeftKind::Unknown, count: 8, names },
            ]
        );
    }

    #[test]
    fn a_name_is_one_short_line() {
        assert_eq!(short_name("  Псалом\t 23\n"), "Псалом 23");
        assert_eq!(short_name(&"ж".repeat(100_000)).chars().count(), LONGEST_NAME);
    }

    #[test]
    fn xml_made_to_hold_up_the_reader_is_refused() {
        let many = |piece: &str, times: usize| format!("<song>{}</song>", piece.repeat(times));
        assert_eq!(song_xml(&many("<a/>", 200_000)).unwrap_err(), Reason::DocumentTooLarge);
        assert_eq!(song_xml(&many("<a xmlns:b='c'/>", 100)).unwrap_err(), Reason::DocumentTooLarge);
        assert_eq!(song_xml(&many("<a b='c'/>", 20_000)).unwrap_err(), Reason::DocumentTooLarge);
        let entity = "<!DOCTYPE song [<!ENTITY a \"aaaa\">]><song>&a;</song>";
        assert_eq!(song_xml(entity).unwrap_err(), Reason::DocumentDamaged);
    }
}
