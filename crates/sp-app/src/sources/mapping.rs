//! What a source sent, read as a tree of JSON values, and the parts its mapping picks.
//!
//! - **JSON** is read as it is; numbers stay numbers.
//! - **CSV**: the first row names the columns, and each row after it is a record, so the table
//!   is a list of records (`0.raised` is the first row's `raised`). A cell that is a plain number
//!   (`1520`, `-3.5`; not `01234` or `1,520`) becomes a number. Commas, semicolons or tabs,
//!   whichever the first row uses; quotes as spreadsheets write them.
//! - **XML**: each element is a record of its attributes (`@name`), its child elements (by name;
//!   a name used more than once is a list) and its text (`#text`); an element with only text is
//!   its text. The document is a record holding its root element, so `scores.team.0.@name`.
//! - **RSS and Atom**: the items, as a list of records with `title`, `description` (as plain
//!   text), `link`, `picture`, `id` and `published`, where the item has them.
//! - **Text**: the whole text, trimmed, as a number when it is one; a number in a path picks a
//!   line (`0` is the first).
//!
//! A path is a JSON pointer when it starts with `/`, and dotted otherwise. A document never
//! names the values it sets: those are the mapping's, so a source writes only where its owner
//! said.

use serde_json::{Map, Value};

use super::Trouble;
use super::config::{Format, Rule};

/// The deepest an XML document is read.
const DEEPEST_XML: usize = 64;
/// The most elements and other nodes one XML document may have.
const MOST_XML_NODES: u32 = 200_000;
const MOST_XML_ATTRIBUTES: usize = 64;
const MOST_XML_NAMESPACES: usize = 64;
const MOST_XML_NAMESPACES_IN_SCOPE: usize = 16;

/// `bytes` read as `format`.
pub fn read(format: Format, bytes: &[u8]) -> Result<Value, Trouble> {
    let text = std::str::from_utf8(bytes).map_err(|_| Trouble::Unreadable(format))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match format {
        Format::Json => serde_json::from_str(text).map_err(|_| Trouble::Unreadable(format)),
        Format::Csv => csv(text).ok_or(Trouble::Unreadable(format)),
        Format::Xml => xml(text).map(|document| tree(&document)).ok_or(Trouble::Unreadable(format)),
        Format::Rss => xml(text).and_then(|document| feed(&document)).ok_or(Trouble::Unreadable(format)),
        Format::Text => Ok(scalar(text.trim())),
    }
}

/// What a mapping took from one document: the values it sets, and the fields it didn't find.
#[derive(Debug, Default, PartialEq)]
pub struct Picked {
    pub batch: Vec<(String, Value)>,
    pub missing: Vec<String>,
}

/// The values `rules` set from `document`; with no rules, the whole document as `target`. For
/// a stream, `event` is the event's name (`message` for one without): a rule naming an event
/// takes only that event's documents, and without rules a named event's document goes to
/// `target.event`.
pub fn apply(target: &str, rules: &[Rule], document: &Value, event: Option<&str>) -> Picked {
    let mut picked = Picked::default();
    let event = event.unwrap_or("message");
    if rules.is_empty() {
        let fits = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        let path = if event == "message" || event.is_empty() || event.len() > 64 || !event.chars().all(fits) {
            target.to_owned()
        } else {
            format!("{target}.{event}")
        };
        picked.batch.push((path, document.clone()));
        return picked;
    }
    for rule in rules.iter().filter(|rule| rule.event.as_deref().is_none_or(|wanted| wanted == event)) {
        match pick(document, &rule.from) {
            Some(value) => picked.batch.push((rule.to.clone(), value)),
            None => picked.missing.push(rule.from.clone()),
        }
    }
    picked
}

/// The part of `document` at `from`: a JSON pointer, a dotted path, or all of it when empty.
pub fn pick(document: &Value, from: &str) -> Option<Value> {
    let from = from.trim();
    if from.is_empty() {
        return Some(document.clone());
    }
    if from.starts_with('/') {
        return document.pointer(from).cloned();
    }
    let mut here = document;
    let mut parts = from.split('.').peekable();
    while let Some(part) = parts.next() {
        here = match here {
            Value::Object(map) => map.get(part)?,
            Value::Array(list) => list.get(part.parse::<usize>().ok()?)?,
            // A line of a text.
            Value::String(text) if parts.peek().is_none() => {
                return text.lines().nth(part.parse::<usize>().ok()?).map(|line| scalar(line.trim()));
            }
            _ => return None,
        };
    }
    Some(here.clone())
}

/// A cell or a text: a number when it is plainly one, else the text.
pub fn scalar(text: &str) -> Value {
    if plain_number(text) {
        if let Ok(whole) = text.parse::<i64>() {
            return Value::from(whole);
        }
        if let Some(number) = text.parse::<f64>().ok().and_then(serde_json::Number::from_f64) {
            return Value::Number(number);
        }
    }
    Value::String(text.to_owned())
}

/// `-12`, `0.5`, `1520.25`: digits, at most one point with digits after it, an optional minus,
/// and no leading zero (which a code such as `01234` has).
fn plain_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, part) = match digits.split_once('.') {
        Some((whole, part)) => (whole, Some(part)),
        None => (digits, None),
    };
    text.len() <= 24
        && !whole.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && (whole == "0" || !whole.starts_with('0'))
        && part.is_none_or(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// A CSV table as a list of records named by its first row.
fn csv(text: &str) -> Option<Value> {
    let first_line = text.lines().next().unwrap_or_default();
    let separator = if !first_line.contains(',') && first_line.contains(';') {
        ';'
    } else if !first_line.contains(',') && first_line.contains('\t') {
        '\t'
    } else {
        ','
    };
    let mut rows = csv_rows(text, separator)?.into_iter();
    let Some(names) = rows.next() else { return Some(Value::Array(Vec::new())) };
    let names: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(at, name)| if name.trim().is_empty() { at.to_string() } else { name.trim().to_owned() })
        .collect();
    let records = rows
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .map(|row| {
            let mut record = Map::new();
            for (at, cell) in row.iter().enumerate() {
                let name = names.get(at).cloned().unwrap_or_else(|| at.to_string());
                record.insert(name, scalar(cell.trim()));
            }
            Value::Object(record)
        })
        .collect();
    Some(Value::Array(records))
}

/// The rows and cells of a CSV text. A quote left open is no table.
fn csv_rows(text: &str, separator: char) -> Option<Vec<Vec<String>>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                c => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            c if c == separator => row.push(std::mem::take(&mut cell)),
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if quoted {
        return None;
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    Some(rows)
}

/// An XML document, read with the limits the app reads every other XML with: no document type
/// (so no entity is expanded and nothing it names is fetched), and bounds on nodes, attributes
/// and namespaces.
fn xml(text: &str) -> Option<roxmltree::Document<'_>> {
    if crate::xml_limits::too_many_attributes(text, MOST_XML_ATTRIBUTES)
        || crate::xml_limits::too_many_namespaces(text, MOST_XML_NAMESPACES)
        || crate::xml_limits::too_many_namespaces_in_scope(text, MOST_XML_NAMESPACES_IN_SCOPE)
    {
        return None;
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: MOST_XML_NODES,
        ..roxmltree::ParsingOptions::default()
    };
    let document = roxmltree::Document::parse_with_options(text, options).ok()?;
    // Deeper than is read is no document: the reading below never recurses further.
    // Each node's depth from its parent's, in document order (a parent always comes first).
    let mut depths = vec![0_usize; document.descendants().count() + 1];
    for node in document.root().descendants() {
        let depth = node.parent().map_or(0, |parent| depths.get(parent.id().get_usize()).copied().unwrap_or(0) + 1);
        if depth > DEEPEST_XML + 1 {
            return None;
        }
        if let Some(slot) = depths.get_mut(node.id().get_usize()) {
            *slot = depth;
        }
    }
    Some(document)
}

/// A whole XML document as a record holding its root element.
fn tree(document: &roxmltree::Document<'_>) -> Value {
    let root = document.root_element();
    let mut record = Map::new();
    record.insert(root.tag_name().name().to_owned(), element(root, 0));
    Value::Object(record)
}

fn element(node: roxmltree::Node<'_, '_>, depth: usize) -> Value {
    let text: String = node.children().filter(|child| child.is_text()).filter_map(|child| child.text()).collect();
    let text = text.trim();
    let children: Vec<_> = node.children().filter(|child| child.is_element()).collect();
    if node.attributes().next().is_none() && children.is_empty() {
        return scalar(text);
    }
    let mut record = Map::new();
    for attribute in node.attributes() {
        record.insert(format!("@{}", attribute.name()), scalar(attribute.value()));
    }
    if depth < DEEPEST_XML {
        // A name used more than once is a list, in order.
        let mut uses: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for child in &children {
            *uses.entry(child.tag_name().name()).or_default() += 1;
        }
        for child in &children {
            let name = child.tag_name().name();
            let value = element(*child, depth + 1);
            if uses.get(name).copied().unwrap_or(0) < 2 {
                record.insert(name.to_owned(), value);
            } else if let Value::Array(list) = record.entry(name.to_owned()).or_insert_with(|| Value::Array(Vec::new()))
            {
                list.push(value);
            }
        }
    }
    if !text.is_empty() {
        record.insert("#text".to_owned(), scalar(text));
    }
    Value::Object(record)
}

/// An RSS (2.0 or 1.0) or Atom feed's items, as a list of records.
fn feed(document: &roxmltree::Document<'_>) -> Option<Value> {
    let root = document.root_element();
    let items: Vec<roxmltree::Node<'_, '_>> = match root.tag_name().name() {
        "rss" => root
            .children()
            .find(|child| child.has_tag_name("channel"))?
            .children()
            .filter(|child| child.has_tag_name("item"))
            .collect(),
        "RDF" => root.children().filter(|child| child.has_tag_name("item")).collect(),
        "feed" => root.children().filter(|child| child.has_tag_name("entry")).collect(),
        _ => return None,
    };
    Some(Value::Array(items.into_iter().map(item).collect()))
}

fn item(node: roxmltree::Node<'_, '_>) -> Value {
    let child = |name: &str| node.children().find(|child| child.is_element() && child.tag_name().name() == name);
    let text = |name: &str| {
        child(name).map(|found| {
            found
                .descendants()
                .filter(|part| part.is_text())
                .filter_map(|part| part.text())
                .collect::<String>()
                .trim()
                .to_owned()
        })
    };
    let links: Vec<roxmltree::Node<'_, '_>> = node.children().filter(|child| child.has_tag_name("link")).collect();
    let image = |kind: Option<&str>| kind.is_some_and(|kind| kind.starts_with("image/"));
    let mut record = Map::new();
    if let Some(title) = text("title") {
        record.insert("title".to_owned(), Value::String(plain_text(&title)));
    }
    if let Some(description) = text("description").or_else(|| text("summary")).or_else(|| text("content")) {
        record.insert("description".to_owned(), Value::String(plain_text(&description)));
    }
    let link = links
        .iter()
        .find(|link| link.attribute("href").is_some() && link.attribute("rel").is_none_or(|rel| rel == "alternate"))
        .and_then(|link| link.attribute("href").map(str::to_owned))
        .or_else(|| {
            links.iter().map(|link| link.text().unwrap_or_default().trim().to_owned()).find(|link| !link.is_empty())
        });
    if let Some(link) = link {
        record.insert("link".to_owned(), Value::String(link));
    }
    let picture = node.children().filter(|child| child.is_element()).find_map(|child| match child.tag_name().name() {
        "enclosure" if image(child.attribute("type")) => child.attribute("url"),
        "content" if image(child.attribute("type")) || child.attribute("medium") == Some("image") => {
            child.attribute("url")
        }
        "thumbnail" => child.attribute("url"),
        "link" if child.attribute("rel") == Some("enclosure") && image(child.attribute("type")) => {
            child.attribute("href")
        }
        _ => None,
    });
    if let Some(picture) = picture {
        record.insert("picture".to_owned(), Value::String(picture.to_owned()));
    }
    if let Some(id) = text("guid").or_else(|| text("id")) {
        record.insert("id".to_owned(), Value::String(id));
    }
    if let Some(published) = text("pubDate").or_else(|| text("published")).or_else(|| text("updated")) {
        record.insert("published".to_owned(), Value::String(published));
    }
    Value::Object(record)
}

/// A feed's text as plain words: markup taken out, the common entities written as their
/// characters, and runs of spaces made one.
fn plain_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule(from: &str, to: &str) -> Rule {
        Rule { from: from.to_owned(), to: to.to_owned(), event: None }
    }

    #[test]
    fn a_whole_json_object_is_a_record_and_an_array_a_list() {
        let record = read(Format::Json, br#"{"raised": 1520, "goal": 5000.5, "name": "Spring"}"#).expect("json");
        assert_eq!(apply("fundraiser", &[], &record, None).batch, [("fundraiser".to_owned(), record.clone())]);
        let list = read(Format::Json, br#"[{"name":"A"},{"name":"B"}]"#).expect("json");
        assert_eq!(apply("needs", &[], &list, None).batch, [("needs".to_owned(), list.clone())]);
    }

    #[test]
    fn json_fields_are_picked_by_dotted_path_or_pointer_and_numbers_stay_numbers() {
        let document =
            read(Format::Json, br#"{"data": {"total": 1520, "goal": 5000.25, "items": [{"t": "x"}, {"t": "y"}]}}"#)
                .expect("json");
        let picked = apply(
            "fundraiser",
            &[
                rule("data.total", "fundraiser.raised"),
                rule("/data/goal", "fundraiser.goal"),
                rule("data.items.1.t", "fundraiser.last"),
                rule("data.nothing", "fundraiser.gone"),
            ],
            &document,
            None,
        );
        assert_eq!(
            picked.batch,
            [
                ("fundraiser.raised".to_owned(), json!(1520)),
                ("fundraiser.goal".to_owned(), json!(5000.25)),
                ("fundraiser.last".to_owned(), json!("y")),
            ]
        );
        assert!(picked.batch[0].1.is_i64() && picked.batch[1].1.is_f64());
        assert_eq!(picked.missing, ["data.nothing"]);
    }

    #[test]
    fn csv_rows_are_records_named_by_the_first_row() {
        let text = "\u{feff}name,raised,zip,note\r\nAnna,1520,01234,\"Says \"\"hi\"\", twice\"\r\nBen,-3.5,0,\"two\nlines\"\r\n\r\n";
        let table = read(Format::Csv, text.as_bytes()).expect("csv");
        assert_eq!(
            table,
            json!([
                {"name": "Anna", "raised": 1520, "zip": "01234", "note": "Says \"hi\", twice"},
                {"name": "Ben", "raised": -3.5, "zip": 0, "note": "two\nlines"},
            ])
        );
        assert_eq!(pick(&table, "1.name"), Some(json!("Ben")));
        assert_eq!(pick(&table, "0.raised"), Some(json!(1520)));
        let semicolons = read(Format::Csv, b"a;b\n1;2,5\n").expect("csv");
        assert_eq!(semicolons, json!([{"a": 1, "b": "2,5"}]));
        assert_eq!(read(Format::Csv, b"a,b\n\"open,2\n"), Err(Trouble::Unreadable(Format::Csv)));
    }

    #[test]
    fn xml_is_read_by_a_simple_path() {
        let text = r#"<?xml version="1.0"?>
            <scores updated="12:01">
              <team name="Home"><score>3</score></team>
              <team name="Away"><score>1</score></team>
              <period>2</period>
              <note lang="en">Half time</note>
            </scores>"#;
        let document = read(Format::Xml, text.as_bytes()).expect("xml");
        assert_eq!(pick(&document, "scores.team.0.@name"), Some(json!("Home")));
        assert_eq!(pick(&document, "scores.team.1.score"), Some(json!(1)));
        assert_eq!(pick(&document, "scores.period"), Some(json!(2)));
        assert_eq!(pick(&document, "scores.@updated"), Some(json!("12:01")));
        assert_eq!(pick(&document, "scores.note.#text"), Some(json!("Half time")));
        // Three of a name are one list, in order.
        let three = read(Format::Xml, b"<a><b>1</b><b>2</b><b>3</b></a>").expect("xml");
        assert_eq!(three, json!({"a": {"b": [1, 2, 3]}}));
    }

    #[test]
    fn xml_with_a_document_type_or_too_deep_is_refused() {
        let entities = br#"<?xml version="1.0"?><!DOCTYPE a [<!ENTITY x "xxxxxxxx">]><a>&x;&x;</a>"#;
        assert_eq!(read(Format::Xml, entities), Err(Trouble::Unreadable(Format::Xml)));
        let deep = format!("{}{}", "<a>".repeat(DEEPEST_XML + 5), "</a>".repeat(DEEPEST_XML + 5));
        assert_eq!(read(Format::Xml, deep.as_bytes()), Err(Trouble::Unreadable(Format::Xml)));
        let fine = format!("{}{}", "<a>".repeat(DEEPEST_XML), "</a>".repeat(DEEPEST_XML));
        assert!(read(Format::Xml, fine.as_bytes()).is_ok());
    }

    #[test]
    fn rss_items_are_a_list_of_records() {
        let text = r#"<?xml version="1.0"?>
            <rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/">
              <channel><title>Prayer needs</title>
                <item>
                  <title>For the Smith family</title>
                  <description><![CDATA[<p>Healing &amp; rest</p>]]></description>
                  <link>https://example.org/needs/1</link>
                  <guid>need-1</guid>
                  <enclosure url="https://example.org/1.jpg" type="image/jpeg" length="1"/>
                </item>
                <item><title>Mission trip</title><media:thumbnail url="https://example.org/2.png"/></item>
              </channel>
            </rss>"#;
        let items = read(Format::Rss, text.as_bytes()).expect("rss");
        assert_eq!(
            items,
            json!([
                {"title": "For the Smith family", "description": "Healing & rest", "link": "https://example.org/needs/1",
                 "picture": "https://example.org/1.jpg", "id": "need-1"},
                {"title": "Mission trip", "picture": "https://example.org/2.png"},
            ])
        );
    }

    #[test]
    fn atom_entries_are_a_list_of_records() {
        let text = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>T</title>
            <entry><title>Anna's story</title><summary>Thank you all</summary>
              <link rel="alternate" href="https://example.org/a"/>
              <link rel="enclosure" type="image/png" href="https://example.org/a.png"/>
              <id>urn:a</id><updated>2026-12-18T10:00:00Z</updated></entry>
            </feed>"#;
        let items = read(Format::Rss, text.as_bytes()).expect("atom");
        assert_eq!(
            items,
            json!([{"title": "Anna's story", "description": "Thank you all", "link": "https://example.org/a",
                    "picture": "https://example.org/a.png", "id": "urn:a", "published": "2026-12-18T10:00:00Z"}])
        );
        assert_eq!(read(Format::Rss, b"<html/>"), Err(Trouble::Unreadable(Format::Rss)));
    }

    #[test]
    fn text_is_a_number_when_it_is_one_and_lines_can_be_picked() {
        assert_eq!(read(Format::Text, b" 1520\n").expect("text"), json!(1520));
        let text = read(Format::Text, b"Raised so far\n1520\nThank you").expect("text");
        assert_eq!(text, json!("Raised so far\n1520\nThank you"));
        assert_eq!(pick(&text, "1"), Some(json!(1520)));
        assert_eq!(pick(&text, "2"), Some(json!("Thank you")));
        assert_eq!(pick(&text, "9"), None);
        assert_eq!(read(Format::Text, &[0xff, 0xfe, 0x00]), Err(Trouble::Unreadable(Format::Text)));
    }

    #[test]
    fn plain_numbers_only_become_numbers() {
        for (text, number) in [("0", json!(0)), ("-12", json!(-12)), ("0.5", json!(0.5)), ("1520.25", json!(1520.25))] {
            assert_eq!(scalar(text), number, "{text}");
        }
        for text in ["01234", "1,520", "1e5", "+3", "1.", ".5", "12 ", "", "NaN", "inf", "-"] {
            assert_eq!(scalar(text), json!(text), "{text}");
        }
    }

    #[test]
    fn a_stream_event_name_picks_rules_and_places_a_whole_document() {
        let document = json!({"text": "For the Smith family"});
        let only_need = Rule { event: Some("need".to_owned()), ..rule("text", "prayer.need") };
        assert_eq!(apply("prayer", std::slice::from_ref(&only_need), &document, Some("need")).batch.len(), 1);
        assert!(apply("prayer", std::slice::from_ref(&only_need), &document, Some("total")).batch.is_empty());
        assert!(apply("prayer", &[only_need], &document, None).batch.is_empty());
        assert_eq!(apply("prayer", &[], &document, Some("need")).batch[0].0, "prayer.need");
        assert_eq!(apply("prayer", &[], &document, Some("message")).batch[0].0, "prayer");
        // A name that isn't a value's name never reaches outside the source's own value.
        assert_eq!(apply("prayer", &[], &document, Some("../x y")).batch[0].0, "prayer");
    }
}
