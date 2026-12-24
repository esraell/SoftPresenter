//! A set of the program whose songs [`marked_song`](crate::marked_song) reads: XML, `set` holding
//! `slide_groups`, each `slide_group` an item in the order it is shown, of a `type`: `song`,
//! `scripture`, or `custom` for slides written in the set itself.
//!
//! From the format's published page. A song is named there by `name` alone; `song_named` finds it
//! among the library's songs. The words of the set's own slides don't come: each such item is a
//! placeholder, counted. The file isn't trusted: its XML is read as a song's is.

use roxmltree::Node;

use crate::Reason;
use crate::carried::{CarriedItem, CarriedPlaylist, LeftBehind, LeftKind, MOST_CARRIED_ITEMS};
use crate::reading::{Tally, holds_something, short_name, song_xml, text_in};

/// Reads a set from its file's text: the playlist, and what of it stays behind. `file_title` is
/// its name when the file gives none. `song_named` gives the key and the title of the one song of
/// that name; `None` for a song that isn't there, or for a name more than one has.
pub fn read_marked_set(
    text: &str,
    file_title: &str,
    song_named: &dyn Fn(&str) -> Option<(String, String)>,
) -> Result<(CarriedPlaylist, Vec<LeftBehind>), Reason> {
    let document = song_xml(text)?;
    let root = document.root_element();
    if root.tag_name().name() != "set" {
        return Err(Reason::DocumentDamaged);
    }
    let mut tally = Tally::default();
    let mut name = short_name(root.attribute("name").unwrap_or_default());
    if name.is_empty() {
        name = short_name(file_title);
    }
    attributes(root, &["name"], &mut tally);
    let mut playlist = CarriedPlaylist { name, ..CarriedPlaylist::default() };
    for part in root.children().filter(|child| child.is_element()) {
        if part.tag_name().name() != "slide_groups" {
            other(part, &mut tally);
            continue;
        }
        for item in part.children().filter(|child| child.is_element()) {
            if item.tag_name().name() != "slide_group" {
                other(item, &mut tally);
            } else if playlist.items.len() >= MOST_CARRIED_ITEMS {
                tally.add(LeftKind::Cut, 1);
            } else {
                playlist.items.push(read_item(item, song_named, &mut tally));
            }
        }
    }
    Ok((playlist, tally.done()))
}

fn read_item(item: Node, song_named: &dyn Fn(&str) -> Option<(String, String)>, tally: &mut Tally) -> CarriedItem {
    attributes(item, &["name", "type", "seconds", "loop"], tally);
    let seconds = item.attribute("seconds").unwrap_or_default().trim();
    let advances = !seconds.is_empty() && seconds.parse() != Ok(0.0_f64);
    let loops = item.attribute("loop").is_some_and(|loops| loops.trim().eq_ignore_ascii_case("true"));
    tally.add(LeftKind::Playback, usize::from(advances) + usize::from(loops));
    let mut title = String::new();
    for child in item.children().filter(|child| child.is_element()) {
        match child.tag_name().name() {
            "title" => title = short_name(&text_in(child)),
            "notes" => tally.add(LeftKind::Notes, usize::from(!text_in(child).trim().is_empty())),
            // The verses of a passage, or what the set's own slides hold: said with their item.
            "subtitle" | "slides" => {}
            _ => other(child, tally),
        }
    }
    let named = item.attribute("name").unwrap_or_default().trim();
    let name = if named.is_empty() { title } else { short_name(named) };
    match item.attribute("type").unwrap_or_default().trim() {
        "song" => {
            let (key, title) = song_named(named).unwrap_or_else(|| (named.to_owned(), name));
            CarriedItem::Song { key, title, arrangement: None }
        }
        "scripture" => CarriedItem::Passage(name),
        _ => {
            tally.named(LeftKind::Unknown, &name);
            CarriedItem::Other(name)
        }
    }
}

/// Counts the attributes that aren't `known`, by name.
fn attributes(node: Node, known: &[&str], tally: &mut Tally) {
    for attribute in node.attributes() {
        if !known.contains(&attribute.name()) && !attribute.value().trim().is_empty() {
            tally.named(LeftKind::Unknown, attribute.name());
        }
    }
}

fn other(node: Node, tally: &mut Tally) {
    if holds_something(node) {
        tally.named(LeftKind::Unknown, node.tag_name().name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SET: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<set name="Утро">
  <slide_groups>
    <slide_group name="Welcome" type="custom" seconds="10" loop="true">
      <title>Welcome</title><subtitle></subtitle><notes>Smile</notes>
      <slides><slide><body>Good morning</body></slide></slides>
    </slide_group>
    <slide_group name="Harbour" type="song"/>
    <slide_group name="Not Here" type="song" seconds="0" loop="false" stage="left"/>
    <slide_group name="" type="scripture">
      <title>John 3:16</title><slides><slide><body>words</body></slide></slides><notes/>
    </slide_group>
    <slide_group name="Sea" type="dial"><dial>3</dial></slide_group>
  </slide_groups>
</set>
"#;

    fn read(text: &str) -> Result<(CarriedPlaylist, Vec<LeftBehind>), Reason> {
        let harbour = |name: &str| (name == "Harbour").then(|| ("Sea/Harbour".to_owned(), "Quiet Harbour".to_owned()));
        read_marked_set(text, "Sunday", &harbour)
    }

    #[test]
    fn a_set_comes_with_each_kind_of_item_and_what_stays_behind() {
        let (playlist, left) = read(SET).unwrap();
        let song = |key: &str, title: &str| CarriedItem::Song {
            key: key.to_owned(),
            title: title.to_owned(),
            arrangement: None,
        };
        assert_eq!(playlist.name, "Утро");
        assert_eq!(
            playlist.items,
            [
                CarriedItem::Other("Welcome".to_owned()),
                song("Sea/Harbour", "Quiet Harbour"),
                song("Not Here", "Not Here"),
                CarriedItem::Passage("John 3:16".to_owned()),
                CarriedItem::Other("Sea".to_owned()),
            ]
        );
        let kind = |kind: LeftKind, count: usize, names: &[&str]| LeftBehind {
            kind,
            count,
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        };
        assert_eq!(
            left,
            [
                kind(LeftKind::Playback, 2, &[]),
                kind(LeftKind::Notes, 1, &[]),
                kind(LeftKind::Unknown, 4, &["Welcome", "stage", "dial", "Sea"]),
            ]
        );
    }

    #[test]
    fn a_set_without_a_name_has_its_files_and_a_long_one_is_cut() {
        let items = "<slide_group name='Harbour' type='song'/>".repeat(MOST_CARRIED_ITEMS + 2);
        let (playlist, left) = read(&format!("<set><slide_groups>{items}</slide_groups></set>")).unwrap();
        assert_eq!((playlist.name.as_str(), playlist.items.len()), ("Sunday", MOST_CARRIED_ITEMS));
        assert_eq!(left, [LeftBehind { kind: LeftKind::Cut, count: 2, names: Vec::new() }]);
        assert_eq!(read("<song><lyrics/></song>").unwrap_err(), Reason::DocumentDamaged);
    }

    #[test]
    fn no_cut_and_no_changed_byte_makes_the_reader_panic() {
        let bytes = SET.trim_end().as_bytes();
        for at in 0..bytes.len() {
            assert!(read(&String::from_utf8_lossy(&bytes[..at])).is_err(), "cut at {at}");
            for other in [b'<', b'>', b'"', b'/', b' ', 0, 0xff] {
                let mut changed = bytes.to_vec();
                changed[at] = other;
                let _ = read(&String::from_utf8_lossy(&changed));
            }
        }
    }
}
