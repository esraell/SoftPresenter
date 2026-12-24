//! Playlists of another program's library, taken in with their songs (`find_songs`, `find_songs_cli`).
//!
//! The look before lists every playlist found with nothing ticked ([`TICKED`]); those chosen bring
//! their songs with them. Each becomes a playlist of its own at the end of the list, never in the
//! place of one there, and the operator stays where they are. An item that can't come keeps its
//! place as a placeholder with its name, and the import's report names it. The mark a playlist is
//! made with ([`ServiceOrigin`]) lets the import's Undo find it again, after a restart too, and
//! tells whether anybody changed it since: one changed, or open in front, stays.

use std::collections::HashSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sp_model::Uuid;
use sp_model::carried::{CarriedItem, CarriedPlaylist};

use crate::i18n::{count, t, tf, tn};
use crate::import_report::Part;
use crate::service::{Item, Service, ServiceOrigin, Services};

/// Whether a playlist found is ticked before anybody chose.
pub const TICKED: bool = false;
/// Whose mark it is on a playlist an import made.
const SOURCE: &str = "import";

/// A playlist found in a library, to choose.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub list: Arc<CarriedPlaylist>,
    /// Its songs new to the library, by their import keys' hashes: they come in with it.
    pub new: Vec<u64>,
    /// How many of its songs aren't in the library found, or can't come.
    pub missing: usize,
}

/// The keys, in the library found, of the songs these playlists name.
pub fn songs_of(lists: &[Found]) -> HashSet<String> {
    let key = |item: &CarriedItem| match item {
        CarriedItem::Song { key, .. } => Some(key.clone()),
        _ => None,
    };
    lists.iter().flat_map(|found| &found.list.items).filter_map(key).collect()
}

/// A playlist's name with the folders it is in there: "2026 › Feasts › Easter".
pub fn full_name(list: &CarriedPlaylist) -> String {
    let named = if list.name.is_empty() { nameless() } else { &list.name };
    list.folders.iter().map(String::as_str).chain([named]).collect::<Vec<_>>().join(" \u{203a} ")
}

fn nameless() -> &'static str {
    t("settings.find.list.nameless", "Without a name")
}

/// What the list to choose from says beside a playlist: its day when it has one, how many items,
/// and how many of its songs come with it.
pub fn note(found: &Found) -> String {
    let items = found.list.items.len() as u64;
    let is_song = |item: &&CarriedItem| matches!(item, CarriedItem::Song { .. });
    let songs = found.list.items.iter().filter(is_song).count();
    let mut said: Vec<String> = found.list.when.map(crate::import_report::day).into_iter().collect();
    said.push(tn("settings.find.list.items", items, "{n} item", "{n} items", &[]));
    if songs > 0 {
        said.push(tf(
            "settings.find.list.songs",
            "{n} of {all} songs come",
            &[("n", &count(songs.saturating_sub(found.missing) as u64)), ("all", &count(songs as u64))],
        ));
    }
    said.retain(|said| !said.is_empty());
    said.join(" \u{b7} ")
}

/// How many playlists of a source are ticked.
pub fn ticked_words(ticked: usize, all: usize) -> String {
    tf(
        "settings.find.choosing_lists",
        "{n} of {all} playlists ticked",
        &[("n", &count(ticked as u64)), ("all", &count(all as u64))],
    )
}

/// What the line beside Import says of the playlists ticked.
pub fn coming_words(lists: usize) -> String {
    tn(
        "settings.find.coming_lists",
        lists as u64,
        "{n} playlist comes in with its songs, ticked or not.",
        "{n} playlists come in with their songs, ticked or not.",
        &[],
    )
}

/// How many playlists came in, as the card, the notice and the report say it.
pub fn came_words(lists: usize) -> String {
    tn("settings.find.came_lists", lists as u64, "{n} playlist came in.", "{n} playlists came in.", &[])
}

/// How many chosen playlists didn't come in, as the import ended before their songs were all in.
pub fn out_words(lists: usize) -> String {
    tn(
        "settings.find.lists_out",
        lists as u64,
        "{n} playlist didn\u{2019}t come in.",
        "{n} playlists didn\u{2019}t come in.",
        &[],
    )
}

/// A playlist that came in, as the import's report keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameList {
    /// Its mark in the app.
    pub key: String,
    /// Its name here, and there with its folders.
    pub name: String,
    pub was: String,
    /// Songs that aren't in the library, by title: a placeholder keeps the place of each.
    pub missing: Vec<String>,
    /// Songs found by their file's name only.
    pub by_name: Vec<String>,
    /// Songs it had sung in an order of its own, each with that order's name ("River: Short").
    pub orders: Vec<String>,
    /// Items that aren't taken in yet (pictures, videos, passages, whatever else), by name: a
    /// placeholder keeps the place of each.
    pub kept: Vec<String>,
}

/// What a playlist found holds in memory, in bytes.
pub fn held(found: &Found) -> usize {
    let list = &*found.list;
    let names = |names: &[String]| names.iter().map(|name| size_of::<String>() + name.capacity()).sum::<usize>();
    let items = list.items.iter().map(|item| match item {
        CarriedItem::Song { key, title, arrangement } => {
            key.capacity() + title.capacity() + arrangement.as_ref().map_or(0, String::capacity)
        }
        CarriedItem::Heading(name) | CarriedItem::Passage(name) | CarriedItem::Other(name) => name.capacity(),
        CarriedItem::Media(file) => {
            let other = file.other.as_ref().map_or(0, |other| other.as_os_str().len());
            file.name.capacity() + file.path.as_os_str().len() + other
        }
    });
    size_of::<Found>()
        + size_of::<CarriedPlaylist>()
        + list.id.capacity()
        + list.name.capacity()
        + names(&list.folders)
        + names(&list.by_name)
        + list.items.capacity() * size_of::<CarriedItem>()
        + items.sum::<usize>()
        + found.new.capacity() * size_of::<u64>()
}

/// A playlist of the app made of one that was found, and what the report says of it. `key` is its
/// mark; `song` gives a song as an item of the app by its key there.
pub fn made(list: &CarriedPlaylist, key: String, song: impl Fn(&str) -> Option<Item>) -> (Service, CameList) {
    let name = if list.name.is_empty() { nameless().to_owned() } else { list.name.clone() };
    let mut came = CameList {
        key,
        name: name.clone(),
        was: full_name(list),
        by_name: list.by_name.clone(),
        ..CameList::default()
    };
    let mut items = Vec::with_capacity(list.items.len());
    for item in &list.items {
        let kept = match item {
            CarriedItem::Song { key, title, arrangement } => {
                items.push(match song(key) {
                    Some(item) => {
                        came.orders.extend(arrangement.as_ref().map(|order| format!("{title}: {order}")));
                        item
                    }
                    None => {
                        let name = crate::load::song_pair::title_words(title);
                        came.missing.push(name.clone());
                        Item::Placeholder { name }
                    }
                });
                continue;
            }
            CarriedItem::Heading(name) => {
                items.push(Item::Header { name: name.clone() });
                continue;
            }
            CarriedItem::Media(file) => &file.name,
            CarriedItem::Passage(name) | CarriedItem::Other(name) => name,
        };
        let kept = if kept.is_empty() { nameless() } else { kept };
        came.kept.push(kept.to_owned());
        items.push(Item::Placeholder { name: kept.to_owned() });
    }
    (Service { name, items, uids: Default::default(), origin: None }, came)
}

/// Puts it at the end of the playlists, under a name none of them has, with its mark. The playlist
/// in front stays in front. The caller has the playlists saved, once for all that come.
pub fn put(services: &mut Services, mut list: Service, came: &mut CameList) {
    let mut name = list.name.clone();
    let mut n = 2;
    while services.list.iter().any(|have| have.name == name) {
        name = format!("{} ({n})", list.name);
        n += 1;
    }
    list.name.clone_from(&name);
    came.name = name;
    list.origin = Some(ServiceOrigin {
        source: SOURCE.to_owned(),
        key: came.key.clone(),
        made: list.fingerprint(),
        keeps_repeats: true,
        date: None,
        newer: None,
        removed: false,
    });
    services.list.push(list);
}

/// Puts playlists taken back into the list again (Redo), those not there already.
pub fn put_back(services: &mut Services, lists: &[Service]) -> Vec<String> {
    let mut keys = Vec::new();
    for list in lists {
        let Some(key) = mark_of(list).filter(|key| !services.list.iter().any(|have| mark_of(have) == Some(*key)))
        else {
            continue;
        };
        let mut came = CameList { key: key.to_owned(), ..CameList::default() };
        put(services, list.clone(), &mut came);
        keys.push(came.key);
        services.changed = true;
    }
    keys
}

/// The mark of the playlist at this place among those of an import: with its id there, which a
/// later import may know it by.
pub fn mark(report: Uuid, at: usize, list: &CarriedPlaylist) -> String {
    format!("{report}/{at}/{}", list.id)
}

/// The mark of a playlist an import made.
pub fn mark_of(list: &Service) -> Option<&str> {
    list.origin.as_ref().filter(|origin| origin.source == SOURCE).map(|origin| origin.key.as_str())
}

/// Whether nobody has changed a playlist an import made.
fn untouched(list: &Service) -> bool {
    list.origin.as_ref().is_some_and(|origin| origin.made == list.fingerprint())
}

/// The playlists of the import of this report that nobody has changed.
pub fn of_import(services: &Services, report: Uuid) -> Vec<Service> {
    let start = format!("{report}/");
    let its = |list: &&Service| mark_of(list).is_some_and(|key| key.starts_with(&start)) && untouched(list);
    services.list.iter().filter(its).cloned().collect()
}

/// The places of these playlists that can go: not changed since, and not in front.
pub fn that_go(services: &Services, lists: &[Service]) -> Vec<usize> {
    let keys: HashSet<&str> = lists.iter().filter_map(mark_of).collect();
    let goes = |at: usize, list: &Service| {
        at != services.front_at() && mark_of(list).is_some_and(|key| keys.contains(key)) && untouched(list)
    };
    services.list.iter().enumerate().filter(|(at, list)| goes(*at, list)).map(|(at, _)| at).collect()
}

/// The playlists of this import that are there and don't go (`going`: the places of those that
/// do), by name.
pub fn that_stay(services: &Services, report: Uuid, going: &[usize]) -> Vec<String> {
    let start = format!("{report}/");
    let its = |(at, list): &(usize, &Service)| {
        !going.contains(at) && mark_of(list).is_some_and(|key| key.starts_with(&start))
    };
    services.list.iter().enumerate().filter(its).map(|(_, list)| list.name.clone()).collect()
}

/// What the report says of the playlists that came in: how many, and what of them needs a look.
pub fn parts(lists: &[CameList]) -> Vec<Part> {
    if lists.is_empty() {
        return Vec::new();
    }
    let named = |list: &CameList| {
        let was = if list.was == list.name { String::new() } else { list.was.clone() };
        (list.name.clone(), was)
    };
    let mut parts = vec![Part { said: came_words(lists.len()), names: lists.iter().map(named).collect(), care: false }];
    let mut look = |of: fn(&CameList) -> &Vec<String>, said: fn(u64) -> String| {
        let named = |list: &CameList| -> Vec<(String, String)> {
            of(list).iter().map(|name| (name.clone(), list.name.clone())).collect()
        };
        let names: Vec<(String, String)> = lists.iter().flat_map(named).collect();
        if !names.is_empty() {
            parts.push(Part { said: said(names.len() as u64), names, care: true });
        }
    };
    look(|list| &list.missing, missing_words);
    look(|list| &list.by_name, by_name_words);
    look(|list| &list.orders, orders_words);
    look(|list| &list.kept, kept_words);
    parts
}

fn missing_words(n: u64) -> String {
    tn(
        "settings.import_report.lists.missing",
        n,
        "{n} song of the playlists isn\u{2019}t in your library. Its place is kept, with its title.",
        "{n} songs of the playlists aren\u{2019}t in your library. Their places are kept, with their titles.",
        &[],
    )
}

fn by_name_words(n: u64) -> String {
    tn(
        "settings.import_report.lists.by_name",
        n,
        "{n} song of the playlists was found by the name of its file only. Check that it is the right one.",
        "{n} songs of the playlists were found by the names of their files only. Check that they are the right ones.",
        &[],
    )
}

fn orders_words(n: u64) -> String {
    tn(
        "settings.import_report.lists.orders",
        n,
        "{n} song had an order of its own in a playlist. Here it has the song\u{2019}s usual order.",
        "{n} songs had an order of their own in a playlist. Here they have the song\u{2019}s usual order.",
        &[],
    )
}

fn kept_words(n: u64) -> String {
    tn(
        "settings.import_report.lists.kept",
        n,
        "{n} item of the playlists didn\u{2019}t come in: a picture, video, passage or something else. Its place is kept, with its name.",
        "{n} items of the playlists didn\u{2019}t come in: pictures, videos, passages or something else. Their places are kept, with their names.",
        &[],
    )
}

/// What Undo Import says of the playlists that went.
pub fn back_words(went: usize) -> String {
    tn(
        "settings.import_report.lists.back",
        went as u64,
        "{n} playlist was taken back.",
        "{n} playlists were taken back.",
        &[],
    )
}

/// And of those that stay.
pub fn stay_words(stay: usize) -> String {
    tn(
        "settings.import_report.lists.stay",
        stay as u64,
        "{n} playlist stays: it was changed since, or is open.",
        "{n} playlists stay: they were changed since, or are open.",
        &[],
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sp_model::carried::CarriedFile;

    /// A playlist made by hand with every kind of item.
    pub(crate) fn carried() -> CarriedPlaylist {
        let song = |key: &str, order: Option<&str>| CarriedItem::Song {
            key: key.to_owned(),
            title: key.to_owned(),
            arrangement: order.map(str::to_owned),
        };
        let dawn = CarriedFile { path: "Media/Dawn.mp4".into(), other: None, name: "Dawn".to_owned(), looping: true };
        CarriedPlaylist {
            id: "sunday".to_owned(),
            name: "Sunday".to_owned(),
            folders: vec!["2026".to_owned()],
            items: vec![
                CarriedItem::Heading("Worship".to_owned()),
                song("River", Some("Short")),
                song("Gone", None),
                CarriedItem::Media(dawn),
                CarriedItem::Passage("John 3:16".to_owned()),
                CarriedItem::Other(String::new()),
            ],
            by_name: vec!["River".to_owned()],
            ..CarriedPlaylist::default()
        }
    }

    pub(crate) fn bring(services: &mut Services, report: Uuid, at: usize) -> CameList {
        let list = carried();
        let river = |key: &str| (key == "River").then(|| Item::song("river-id", "River"));
        let (list, mut came) = made(&list, mark(report, at, &list), river);
        put(services, list, &mut came);
        came
    }

    #[test]
    fn a_playlist_taken_back_comes_again_once_and_can_go_again() {
        let mut services = Services::default();
        let report = Uuid::new_v4();
        bring(&mut services, report, 0);
        let lists = of_import(&services, report);
        assert!(put_back(&mut services, &lists).is_empty(), "it is there");
        services.remove_at(1);
        // Another of its name was made meanwhile.
        services.list[0].name = "Sunday".to_owned();
        assert_eq!(put_back(&mut services, &lists).len(), 1);
        assert_eq!((services.list[1].name.as_str(), services.current), ("Sunday (2)", 0));
        assert_eq!(that_go(&services, &lists), [1]);
    }

    #[test]
    fn every_item_keeps_its_place_and_what_didnt_come_is_named() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut services = Services::default();
            let came = bring(&mut services, Uuid::new_v4(), 0);
            let place = |name: &str| Item::Placeholder { name: name.to_owned() };
            assert_eq!(
                services.list[1].items,
                [
                    Item::Header { name: "Worship".to_owned() },
                    Item::song("river-id", "River"),
                    place("Gone"),
                    place("Dawn"),
                    place("John 3:16"),
                    place("Without a name"),
                ]
            );
            assert_eq!((came.was.as_str(), services.current), ("2026 \u{203a} Sunday", 0), "nobody is moved");
            assert_eq!((&came.missing, &came.orders), (&vec!["Gone".to_owned()], &vec!["River: Short".to_owned()]));
            let counts: Vec<usize> = parts(&[came]).iter().map(|part| part.names.len()).collect();
            assert_eq!(counts, [1, 1, 1, 1, 3]);
        });
    }

    #[test]
    fn its_row_says_how_many_of_its_songs_come() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let found = Found { list: Arc::new(carried()), new: Vec::new(), missing: 1 };
            assert_eq!(note(&found), "6 items \u{b7} 1 of 2 songs come");
        });
    }

    #[test]
    fn a_playlist_is_never_put_over_another_and_only_untouched_ones_go_again() {
        let mut services = Services::default();
        services.list[0].name = "Sunday".to_owned();
        let report = Uuid::new_v4();
        for at in 0..4 {
            bring(&mut services, report, at);
        }
        bring(&mut services, Uuid::new_v4(), 0);
        let names: Vec<&str> = services.list.iter().map(|list| list.name.as_str()).collect();
        assert_eq!(names, ["Sunday", "Sunday (2)", "Sunday (3)", "Sunday (4)", "Sunday (5)", "Sunday (6)"]);
        // One renamed, one with an item taken out, one in front: they stay.
        services.list[1].name = "Ours".to_owned();
        services.list[2].items.pop();
        services.current = 3;
        let lists = of_import(&services, report);
        assert_eq!(lists.len(), 2, "those nobody changed");
        assert_eq!(that_go(&services, &lists), [4], "not the one in front, nor another import's");
        assert_eq!(that_stay(&services, report, &[4]), ["Ours", "Sunday (3)", "Sunday (4)"]);
        // After a restart too.
        let services = Services::from_json(&services.to_json()).unwrap();
        assert_eq!(that_go(&services, &of_import(&services, report)), [4]);
    }
}
