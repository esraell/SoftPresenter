//! What a Stream Deck's keys show and do: pages of keys, kept in `deck.json` in the data folder.
//!
//! Until someone sets a key, the pages are built from the show ([`from_show`]): Previous, Next
//! and Clear, a key for each prop that puts it on and takes it off, a key for each macro, and
//! two keys to turn the page when there is more than one. They follow the show: a prop added
//! gets its key. The first key set (`deck set`) makes the pages the church's own, and they are
//! kept as they are from then on; `deck clear` goes back to the built ones.

use serde::{Deserialize, Serialize};

use crate::i18n::{t, tf};
use crate::remote::policy::Role;

/// How bright a deck's keys are until it is set, out of 100.
pub const USUAL_BRIGHTNESS: u8 = 70;

/// The colours of the keys built from the show.
pub const STEP_COLOR: &str = "#2f6fb5";
pub const CLEAR_COLOR: &str = "#b3261e";
pub const PROP_COLOR: &str = "#1f8a4c";
pub const PAGE_COLOR: &str = "#4a4f57";

/// Everything kept about the decks: one set of pages, shown on every deck plugged in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// True while the pages are the ones built from the show; `pages` is empty then.
    #[serde(default = "yes")]
    pub automatic: bool,
    /// How bright the keys are, from 0 to 100.
    #[serde(default = "usual_brightness")]
    pub brightness: u8,
    /// What a key may do: a deck runs the show only, as a paired button panel does, unless this
    /// says `control`. It is changed in the file, at the computer.
    #[serde(default = "buttons")]
    pub role: Role,
    #[serde(default)]
    pub pages: Vec<Page>,
    /// The decks SoftPresenter leaves alone, by serial number: another program (Companion) may
    /// own one. Such a deck is never opened, painted or read (`deck off SERIAL`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
    /// The decks someone switched on (`deck on SERIAL`). Away from a Room box a deck is left
    /// alone until it is one of these ([`Layout::uses`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<String>,
}

fn yes() -> bool {
    true
}

fn usual_brightness() -> u8 {
    USUAL_BRIGHTNESS
}

fn buttons() -> Role {
    Role::Buttons
}

impl Default for Layout {
    fn default() -> Layout {
        Layout {
            automatic: true,
            brightness: USUAL_BRIGHTNESS,
            role: Role::Buttons,
            pages: Vec::new(),
            off: Vec::new(),
            on: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The keys with something on them, in any order: each says where it is.
    #[serde(default)]
    pub keys: Vec<Key>,
}

impl Layout {
    /// Whether the deck with this serial number was switched off.
    pub fn is_off(&self, serial: &str) -> bool {
        self.off.iter().any(|off| off.eq_ignore_ascii_case(serial))
    }

    /// Whether SoftPresenter uses the deck with this serial number: as it was switched, else as
    /// decks are here (`taken`: on a Room box, whose desk it is; on any other computer another
    /// program may run it, so it is left alone until someone switches it on).
    pub fn uses(&self, serial: &str, taken: bool) -> bool {
        !self.is_off(serial) && (taken || self.on.iter().any(|on| on.eq_ignore_ascii_case(serial)))
    }
}

impl Page {
    pub fn key(&self, at: usize) -> Option<&Key> {
        self.keys.iter().find(|key| key.at == at)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Which key, counted along the rows from the top left, from 0.
    pub at: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// `#rrggbb`; empty is the usual dark key.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// A picture on the key: a file's whole path, or a name in the app's Images folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// What a press does: SoftPresenter commands, each as the words `sp` would be given, run in
    /// order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action: Vec<Vec<String>>,
    /// What a press does while the key shows "on", when that is something else (a prop's key
    /// takes the prop off). Empty: the same as `action`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub when_on: Vec<Vec<String>>,
    /// What makes the key show "on".
    #[serde(default, skip_serializing_if = "Feedback::is_none")]
    pub feedback: Feedback,
}

/// What makes a key show "on".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Feedback {
    /// Nothing: the key always looks the same.
    #[default]
    None,
    /// A prop (a graphic) is on the screens, by its name.
    Prop { name: String },
    /// The playlist's item with this number (from 1) is the one on screen.
    Item { number: usize },
    /// A live value is there, or is `is` when that is given.
    Value {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is: Option<String>,
    },
}

impl Feedback {
    pub fn is_none(&self) -> bool {
        *self == Feedback::None
    }

    /// As `deck list` says it.
    pub fn words(&self) -> String {
        match self {
            Feedback::None => String::new(),
            Feedback::Prop { name } => format!("on while the prop {name} is on screen"),
            Feedback::Item { number } => format!("on while item {number} is on screen"),
            Feedback::Value { path, is: Some(is) } => format!("on while {path} is {is}"),
            Feedback::Value { path, is: None } => format!("on while {path} has a value"),
        }
    }
}

/// What of the show the keys are built from and lit by.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// Every prop's name, in the app's order.
    pub props: Vec<String>,
    /// The props on the screens now, by name.
    pub props_on: Vec<String>,
    /// Every macro's name and colour (`#rrggbb`).
    pub macros: Vec<(String, String)>,
    /// The playlist item on screen, from 1.
    pub item: Option<usize>,
}

impl Facts {
    /// Whether a key with this feedback shows "on". A value's never does yet: live values are
    /// not in this build.
    pub fn on(&self, feedback: &Feedback) -> bool {
        match feedback {
            Feedback::None | Feedback::Value { .. } => false,
            Feedback::Prop { name } => self.props_on.iter().any(|on| on.eq_ignore_ascii_case(name)),
            Feedback::Item { number } => self.item == Some(*number),
        }
    }
}

fn command(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// The pages built from the show for a deck with this many keys in a row and rows.
///
/// Every page starts with Previous, Next and Clear, so they are always under the same fingers.
/// The props and then the macros fill the keys after them; when they don't fit one page, each
/// page's last two keys turn the page.
pub fn from_show(facts: &Facts, columns: usize, rows: usize) -> Vec<Page> {
    let keys = columns * rows;
    let fixed = vec![
        Key {
            at: 0,
            label: t("streamdeck.key.previous", "Previous").to_owned(),
            color: STEP_COLOR.to_owned(),
            action: vec![command(&["previous"])],
            ..Key::default()
        },
        Key {
            at: 1,
            label: t("streamdeck.key.next", "Next").to_owned(),
            color: STEP_COLOR.to_owned(),
            action: vec![command(&["next"])],
            ..Key::default()
        },
        Key {
            at: 2,
            label: t("streamdeck.key.clear", "Clear").to_owned(),
            color: CLEAR_COLOR.to_owned(),
            action: vec![command(&["clear", "all"])],
            ..Key::default()
        },
    ];
    let props = facts.props.iter().map(|name| Key {
        label: name.clone(),
        color: PROP_COLOR.to_owned(),
        action: vec![vec!["prop".to_owned(), "show".to_owned(), name.clone()]],
        when_on: vec![vec!["prop".to_owned(), "hide".to_owned(), name.clone()]],
        feedback: Feedback::Prop { name: name.clone() },
        ..Key::default()
    });
    let macros = facts.macros.iter().map(|(name, color)| Key {
        label: name.clone(),
        color: color.clone(),
        action: vec![vec!["macro".to_owned(), "run".to_owned(), name.clone()]],
        ..Key::default()
    });
    let content: Vec<Key> = props.chain(macros).collect();
    // A deck too small for the three keys and one more (none is made that small) gets nothing.
    let Some(room) = keys.checked_sub(fixed.len()).filter(|room| *room > 0) else { return Vec::new() };
    let paged = content.len() > room;
    let each = if paged { room.saturating_sub(2).max(1) } else { room };
    let count = content.len().div_ceil(each).max(1);
    (0..count)
        .map(|page| {
            let mut placed = fixed.clone();
            let here = content.iter().skip(page * each).take(each);
            placed.extend(here.enumerate().map(|(at, key)| Key { at: fixed.len() + at, ..key.clone() }));
            if paged && keys >= fixed.len() + 3 {
                let (back, on) = (if page == 0 { count } else { page }, if page + 1 == count { 1 } else { page + 2 });
                let (back, on) = (back.to_string(), on.to_string());
                let back = tf("streamdeck.key.page_back", "‹ Page {page}", &[("page", &back)]);
                let on = tf("streamdeck.key.page_on", "Page {page} ›", &[("page", &on)]);
                placed.push(page_key(keys - 2, back, "previous"));
                placed.push(page_key(keys - 1, on, "next"));
            }
            Page { name: String::new(), keys: placed }
        })
        .collect()
}

fn page_key(at: usize, label: String, way: &str) -> Key {
    Key { at, label, color: PAGE_COLOR.to_owned(), action: vec![command(&["deck", "page", way])], ..Key::default() }
}

/// `#rrggbb` (or `rrggbb`) as a colour.
pub fn color_of(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let part = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

/// A colour as `#rrggbb`.
pub fn color_words(color: sp_model::Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

/// What `deck set PAGE KEY …` asks for, read from its words after the key's number.
///
/// `LABEL… [--color #RRGGBB] [--picture FILE] [--on prop NAME | --on item N | --on value PATH [VALUE]]
/// [--do COMMAND… [--then COMMAND…]] [--when-on COMMAND… [--then COMMAND…]]`
pub fn key_from_words(at: usize, words: &[String]) -> Result<Key, String> {
    let mut key = Key { at, ..Key::default() };
    let mut parts: Vec<(&str, Vec<String>)> = vec![("", Vec::new())];
    for word in words {
        match word.as_str() {
            flag @ ("--color" | "--picture" | "--on" | "--do" | "--then" | "--when-on") => {
                parts.push((flag, Vec::new()))
            }
            other if other.starts_with("--") => return Err(format!("deck set doesn't know {other}. {SET_USAGE}")),
            _ => parts.last_mut().expect("never empty").1.push(word.clone()),
        }
    }
    let mut into_on = false;
    for (flag, said) in parts {
        let missing = || format!("{flag} needs something after it. {SET_USAGE}");
        match flag {
            "" => key.label = said.join(" "),
            "--color" => {
                let color = said.first().ok_or_else(missing)?;
                color_of(color).ok_or_else(|| format!("{color} isn't a colour: give it as #rrggbb."))?;
                key.color = format!("#{}", color.trim_start_matches('#').to_lowercase());
            }
            "--picture" => key.picture = Some(said.first().ok_or_else(missing)?.clone()),
            "--on" => {
                let rest = said.get(1..).unwrap_or_default().join(" ");
                key.feedback = match said.first().map(|kind| kind.to_lowercase()).as_deref() {
                    Some("prop") if !rest.is_empty() => Feedback::Prop { name: rest },
                    Some("item") => Feedback::Item {
                        number: rest.parse().ok().filter(|n| *n > 0).ok_or("--on item needs its number, from 1.")?,
                    },
                    Some("value") if said.len() >= 2 => Feedback::Value {
                        path: said[1].clone(),
                        is: Some(said[2..].join(" ")).filter(|is| !is.is_empty()),
                    },
                    _ => return Err(format!("--on prop NAME, --on item NUMBER, or --on value PATH. {SET_USAGE}")),
                };
            }
            "--do" | "--when-on" | "--then" => {
                if said.is_empty() {
                    return Err(missing());
                }
                into_on = match flag {
                    "--do" => false,
                    "--when-on" => true,
                    _ => into_on,
                };
                if into_on { &mut key.when_on } else { &mut key.action }.push(said);
            }
            _ => unreachable!("only the flags above begin a part"),
        }
    }
    Ok(key)
}

pub const SET_USAGE: &str = "deck set PAGE KEY LABEL [--color #RRGGBB] [--picture FILE] [--on prop NAME | --on item NUMBER | --on value PATH] [--do COMMAND [--then COMMAND]] [--when-on COMMAND]";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn facts(props: usize, macros: usize) -> Facts {
        Facts {
            props: (1..=props).map(|n| format!("Prop {n}")).collect(),
            props_on: Vec::new(),
            macros: (1..=macros).map(|n| (format!("Macro {n}"), "#aa5500".to_owned())).collect(),
            item: None,
        }
    }

    fn labels(page: &Page) -> Vec<(usize, &str)> {
        let mut keys: Vec<(usize, &str)> = page.keys.iter().map(|key| (key.at, key.label.as_str())).collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn the_show_makes_the_first_pages() {
        with_language(Language::English, || {
            let pages = from_show(&facts(2, 1), 8, 4);
            assert_eq!(pages.len(), 1);
            assert_eq!(
                labels(&pages[0]),
                [(0, "Previous"), (1, "Next"), (2, "Clear"), (3, "Prop 1"), (4, "Prop 2"), (5, "Macro 1")]
            );
            let key = |at: usize| pages[0].key(at).expect("a key");
            assert_eq!(key(0).action, [["previous"]]);
            assert_eq!(key(1).action, [["next"]]);
            assert_eq!(key(2).action, [["clear", "all"]]);
            // A prop's key puts it on, takes it off while it is on, and is lit by it.
            assert_eq!(key(3).action, [["prop", "show", "Prop 1"]]);
            assert_eq!(key(3).when_on, [["prop", "hide", "Prop 1"]]);
            assert_eq!(key(3).feedback, Feedback::Prop { name: "Prop 1".to_owned() });
            // A macro's key runs it, in the macro's own colour.
            assert_eq!(key(5).action, [["macro", "run", "Macro 1"]]);
            assert_eq!((key(5).color.as_str(), key(5).feedback.is_none()), ("#aa5500", true));
            assert_eq!(pages[0].key(6), None);
            // With nothing in the show there is still a page, with the three keys.
            let bare = from_show(&Facts::default(), 8, 4);
            assert_eq!(labels(&bare[0]), [(0, "Previous"), (1, "Next"), (2, "Clear")]);
        });
    }

    #[test]
    fn more_than_fits_goes_on_more_pages_with_keys_to_turn_them() {
        with_language(Language::English, || {
            // 29 fit an XL's one page beside the three; a thirtieth makes two pages of 27 at most.
            assert_eq!(from_show(&facts(20, 9), 8, 4).len(), 1);
            let pages = from_show(&facts(20, 10), 8, 4);
            assert_eq!(pages.len(), 2);
            assert_eq!(pages[0].keys.len(), 3 + 27 + 2);
            assert_eq!(pages[1].keys.len(), 3 + 3 + 2);
            for page in &pages {
                assert_eq!(labels(page)[..3], [(0, "Previous"), (1, "Next"), (2, "Clear")]);
                assert_eq!(page.key(30).map(|key| &key.action), Some(&vec![command(&["deck", "page", "previous"])]));
                assert_eq!(page.key(31).map(|key| &key.action), Some(&vec![command(&["deck", "page", "next"])]));
            }
            assert_eq!(pages[0].key(31).map(|key| key.label.as_str()), Some("Page 2 ›"));
            assert_eq!(pages[1].key(31).map(|key| key.label.as_str()), Some("Page 1 ›"));
            assert_eq!(pages[1].key(30).map(|key| key.label.as_str()), Some("‹ Page 1"));
            assert_eq!(pages[1].key(3).map(|key| key.label.as_str()), Some("Macro 8"));
            // Every prop and macro has exactly one key, and no two keys share a place.
            let mut all: Vec<&str> = pages
                .iter()
                .flat_map(|page| page.keys.iter().filter(|key| (3..30).contains(&key.at)).map(|key| key.label.as_str()))
                .collect();
            assert_eq!(all.len(), 30);
            all.sort_unstable();
            all.dedup();
            assert_eq!(all.len(), 30);
            for page in &pages {
                let mut places: Vec<usize> = page.keys.iter().map(|key| key.at).collect();
                places.sort_unstable();
                places.dedup();
                assert_eq!(places.len(), page.keys.len());
                assert!(places.iter().all(|at| *at < 32));
            }
            // A deck of eight keys: three a page between the fixed keys and the page keys.
            assert_eq!(from_show(&facts(5, 0), 4, 2).len(), 1);
            let small = from_show(&facts(6, 0), 4, 2);
            assert_eq!(small.len(), 2);
            assert_eq!(
                labels(&small[1]),
                [
                    (0, "Previous"),
                    (1, "Next"),
                    (2, "Clear"),
                    (3, "Prop 4"),
                    (4, "Prop 5"),
                    (5, "Prop 6"),
                    (6, "‹ Page 1"),
                    (7, "Page 1 ›")
                ]
            );
        });
    }

    #[test]
    fn a_key_is_on_by_what_the_show_says() {
        let mut facts = facts(2, 0);
        let prop = Feedback::Prop { name: "Prop 2".to_owned() };
        assert!(!facts.on(&prop));
        facts.props_on.push("prop 2".to_owned());
        assert!(facts.on(&prop));
        assert!(!facts.on(&Feedback::Prop { name: "Prop 1".to_owned() }));
        facts.item = Some(3);
        assert!(facts.on(&Feedback::Item { number: 3 }));
        assert!(!facts.on(&Feedback::Item { number: 2 }));
        assert!(!facts.on(&Feedback::None));
        assert!(!facts.on(&Feedback::Value { path: "fundraiser.raised".to_owned(), is: None }));
    }

    #[test]
    fn the_layout_comes_back_from_its_file_as_it_went() {
        let layout = Layout {
            automatic: false,
            brightness: 40,
            role: Role::Buttons,
            pages: vec![Page {
                name: "Stream".to_owned(),
                keys: vec![
                    Key {
                        at: 9,
                        label: "Lower third".to_owned(),
                        color: "#1f8a4c".to_owned(),
                        picture: Some("logo.png".to_owned()),
                        action: vec![command(&["prop", "show", "Lower third"])],
                        when_on: vec![command(&["prop", "hide", "Lower third"])],
                        feedback: Feedback::Prop { name: "Lower third".to_owned() },
                    },
                    Key { at: 0, label: "Next".to_owned(), action: vec![command(&["next"])], ..Key::default() },
                    Key {
                        at: 1,
                        feedback: Feedback::Value { path: "needs.current.text".to_owned(), is: Some("x".to_owned()) },
                        ..Key::default()
                    },
                ],
            }],
            off: vec!["CL12K1A00042".to_owned()],
            on: vec!["CL12K1A00077".to_owned()],
        };
        assert!(layout.is_off("cl12k1a00042") && !layout.is_off("A1"));
        let text = serde_json::to_string_pretty(&layout).expect("JSON");
        assert_eq!(serde_json::from_str::<Layout>(&text).expect("read back"), layout);
        assert!(text.contains(r#""kind": "prop""#) && text.contains(r#""role": "buttons""#), "{text}");
        // A file with nothing in it is the built pages, the usual brightness and the Buttons role.
        assert_eq!(serde_json::from_str::<Layout>("{}").expect("read"), Layout::default());
        // One written by hand with only what matters.
        let by_hand: Layout = serde_json::from_str(
            r#"{"automatic": false, "pages": [{"keys": [{"at": 4, "label": "Go", "action": [["next"]]}]}]}"#,
        )
        .expect("read");
        assert_eq!((by_hand.role, by_hand.brightness), (Role::Buttons, USUAL_BRIGHTNESS));
        assert_eq!(by_hand.pages[0].key(4).map(|key| key.action.clone()), Some(vec![command(&["next"])]));
    }

    #[test]
    fn deck_set_reads_a_key_from_its_words() {
        let words = |text: &str| -> Vec<String> { text.split(' ').map(str::to_owned).collect() };
        let key = key_from_words(
            5,
            &words("Lower third --color #1F8A4C --picture logo.png --on prop Lower third --do prop show Lower third --then audience on --when-on prop hide Lower third"),
        )
        .expect("a key");
        assert_eq!((key.at, key.label.as_str(), key.color.as_str()), (5, "Lower third", "#1f8a4c"));
        assert_eq!(key.picture.as_deref(), Some("logo.png"));
        assert_eq!(key.feedback, Feedback::Prop { name: "Lower third".to_owned() });
        assert_eq!(key.action, [words("prop show Lower third"), words("audience on")]);
        assert_eq!(key.when_on, [words("prop hide Lower third")]);
        let plain = key_from_words(0, &words("Next --do next")).expect("a key");
        assert_eq!((plain.label.as_str(), plain.action.clone(), plain.when_on.len()), ("Next", vec![words("next")], 0));
        assert_eq!(
            key_from_words(0, &words("x --on value needs.current.text")).map(|key| key.feedback),
            Ok(Feedback::Value { path: "needs.current.text".to_owned(), is: None })
        );
        assert_eq!(
            key_from_words(0, &words("x --on item 3")).map(|key| key.feedback),
            Ok(Feedback::Item { number: 3 })
        );
        for wrong in ["x --colour red", "x --color red", "x --do", "x --on", "x --on item none", "x --on prop"] {
            assert!(key_from_words(0, &words(wrong)).is_err(), "{wrong}");
        }
    }

    #[test]
    fn colours_are_read_and_written_as_hex() {
        assert_eq!(color_of("#1f8a4c"), Some([0x1f, 0x8a, 0x4c]));
        assert_eq!(color_of("FFFFFF"), Some([255, 255, 255]));
        for wrong in ["", "#fff", "#gggggg", "#1f8a4c0", "#ééé"] {
            assert_eq!(color_of(wrong), None, "{wrong}");
        }
        assert_eq!(color_words(sp_model::Rgba::rgb(31, 138, 76)), "#1f8a4c");
        for color in [STEP_COLOR, CLEAR_COLOR, PROP_COLOR, PAGE_COLOR] {
            assert!(color_of(color).is_some());
        }
    }
}
