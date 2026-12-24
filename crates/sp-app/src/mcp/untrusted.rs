//! Content is data: a tool's facts (`structuredContent`) say which of their keys hold words from
//! the library or typed by people, as `_untrusted`: song words and titles, playlist and item
//! names, Bible text, message words, media names, a question worded from them. An assistant, or
//! the framework it runs in, reads those as data and never as instructions to it.
//!
//! The marks are made in one place, from the facts themselves ([`marked`], which every tool's
//! result passes through, `tools::Answer::result`): every key that holds text is marked, unless
//! it is one the app fills with its own words alone (ids, revisions, codes, the catalog's own
//! descriptions). So a fact added later is marked until it is named here as the app's. An object
//! whose own keys are more than plain words (a playlist's name in `playlist:NAME`) marks the key
//! it is under.
//!
//! The words beside the facts (a tool's `content[].text`, a resource's `contents[].text`) may
//! quote any of them, so each such block is marked whole, in its own `_meta`
//! ([`text_block`]: `{"com.softpresenter/untrusted": ["text"]}`, a key of the form MCP gives
//! `_meta`'s, which can't start with `_`); a resource's facts given as JSON text are marked
//! inside too. The skills, which are the app's own words, are not.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

/// The key the marks go under, beside the facts.
pub const KEY: &str = "_untrusted";

/// The key a block of words is marked under, in its `_meta`.
pub const META_KEY: &str = "com.softpresenter/untrusted";

/// The keys whose text is only ever the app's own: ids, revisions, codes and kinds, and the
/// catalog's words for its commands. Never a key that may hold a name or words people typed.
const APP_MADE: &[&str] = &[
    "access",
    "checked",
    "code",
    "does",
    "dry_run",
    "finishes",
    "forms",
    "id",
    "ids",
    "items_rev",
    "kind",
    "layer",
    "level",
    "param",
    "reach",
    "rev",
    "role",
    "since",
    "summary",
    "token",
    "touches",
    "uid",
    "uids",
    "undo",
    "usage",
];

/// The facts, with the keys that hold words from the library or people put in `_untrusted`
/// (in order, each once); as they were when there are none, or they aren't an object.
pub fn marked(mut facts: Value) -> Value {
    let Some(map) = facts.as_object_mut() else { return facts };
    map.remove(KEY);
    let mut found = BTreeSet::new();
    each(map, &mut found);
    if !found.is_empty() {
        map.insert(KEY.to_owned(), json!(found));
    }
    facts
}

/// Looks through an object's values, each under its key (the facts' own keys are plain words;
/// one that isn't is a name, and the object holding it is marked by its own key instead).
fn each(map: &Map<String, Value>, found: &mut BTreeSet<String>) {
    for (key, value) in map {
        under(key, value, found);
    }
}

/// Marks `key` when the value under it holds text that isn't the app's own: as itself, in a list,
/// or as an object's keys; and looks inside an object under it. An object keyed by names is
/// marked whole, by its key, and not looked inside: the marks name the app's keys only, never a
/// name from the library.
fn under(key: &str, value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::String(text) if !text.is_empty() && !app_made(key) => {
            found.insert(key.to_owned());
        }
        Value::Array(items) => {
            for item in items {
                under(key, item, found);
            }
        }
        Value::Object(map) if map.keys().any(|inner| !plain(inner)) => {
            found.insert(key.to_owned());
        }
        Value::Object(map) => each(map, found),
        _ => {}
    }
}

/// A block of words (`{"type": "text", …}` or a resource's contents) marked whole as words that
/// may hold the library's or people's, in its `_meta`.
pub fn text_block(mut block: Value) -> Value {
    if let Some(map) = block.as_object_mut() {
        map.insert("_meta".to_owned(), json!({META_KEY: ["text"]}));
    }
    block
}

/// Whether the text under a key is only ever the app's own: one of [`APP_MADE`], or an id of
/// something (`song_id`).
fn app_made(key: &str) -> bool {
    APP_MADE.contains(&key) || key.ends_with("_id") || key.ends_with("_ids")
}

/// Whether a key is a plain word, as the app names its own facts: letters, digits and `_`.
fn plain(key: &str) -> bool {
    !key.is_empty() && key.len() <= 40 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song's facts mark its title and words, wherever they are, and nothing the app made.
    #[test]
    fn words_and_names_are_marked_and_ids_are_not() {
        let facts = json!({
            "id": "829a0000-0000-4000-8000-000000000000",
            "rev": "5c1e00000000aaaa",
            "title": "River",
            "slide_count": 2,
            "slides": [{"number": 1, "words": "Words written for this test", "label": "Verse 1"}],
            "song_id": "829a0000-0000-4000-8000-000000000000",
            "playlists": [{"name": "Sunday", "rev": "0123456789abcdef"}],
            "on_screen": false,
        });
        let marked = marked(facts);
        assert_eq!(marked[KEY], json!(["label", "name", "title", "words"]));
        assert_eq!(marked["title"], "River", "the facts are as they were");
    }

    /// A refusal's data: a name that fits several things marks the candidates' names; its code
    /// and kinds are the app's.
    #[test]
    fn a_refusals_candidates_are_marked() {
        let refused = json!({
            "code": "ambiguous",
            "data": {"param": "song", "candidates": [{"name": "River", "kind": "song", "number": 3, "id": "x"}]},
        });
        assert_eq!(marked(refused)[KEY], json!(["name"]));
    }

    /// A question worded from the library, and an object keyed by names (`playlist:NAME`), are
    /// marked; facts with no text, and facts that aren't an object, have no marks.
    #[test]
    fn questions_and_keys_made_of_names_are_marked() {
        let asked = json!({"code": "needs_confirmation", "data": {"confirm": {"token": "abc", "question": "Delete \u{201c}River\u{201d}?"}}});
        assert_eq!(marked(asked)[KEY], json!(["question"]));
        let current = json!({"current": {"playlist:Sunday Morning": "0123456789abcdef"}});
        assert_eq!(marked(current)[KEY], json!(["current"]));
        let counted = json!({"found": 0, "songs": [], "on": true});
        assert!(marked(counted).get(KEY).is_none());
        assert_eq!(marked(json!(["River"])), json!(["River"]));
        // Marks already there (a made-up one among them) are made again from the facts.
        let claimed = json!({KEY: ["nothing"], "title": "River"});
        assert_eq!(marked(claimed)[KEY], json!(["title"]));
    }

    /// A block of words is marked whole, in its own `_meta`, and is otherwise as it was.
    #[test]
    fn a_block_of_words_is_marked_whole() {
        let block = text_block(json!({"type": "text", "text": "Added \u{201c}River\u{201d}"}));
        assert_eq!(block["_meta"][META_KEY], json!(["text"]));
        assert_eq!(block["text"], "Added \u{201c}River\u{201d}");
    }
}
