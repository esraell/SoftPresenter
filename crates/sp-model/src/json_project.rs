//! A service kept in one file as JSON: `project`, the list of what is shown in it, and `shows`,
//! the songs and other shows it names, by their ids, each as [`json_show`](crate::json_show)
//! reads it. It may be in a zip as `data.json`, with its pictures and videos beside it.
//!
//! The layout was learnt from the format's published page and the program's public source, as facts
//! (docs/licences/song-documents.md says where). The file isn't trusted: it is held to the limits
//! of one show's file, and its songs together to a [`Room`] of slides and text, as many small
//! shows can each make a large song.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::bounded_zip::{ZipLimits, ZipRefusal, for_each_entry, is_zip};
use crate::carried::{
    Carried, CarriedFile, CarriedItem, CarriedPlaylist, CarriedSong, LeftKind, MOST_CARRIED_ITEMS, MOST_CARRIED_SONGS,
};
use crate::json_show::{
    LONGEST_ID, Room, With, fields, filled, how_many, json_value, list, path_of, said, song_in, unknown,
};
use crate::reading::{PartNames, Tally, base_name, short_name};
use crate::{NoWords, Reason, decode_unicode};

/// The file of a zipped project that has its JSON.
const DATA: &str = "data.json";
const LARGEST: u64 = 64 * 1024 * 1024;
const LIMITS: ZipLimits = ZipLimits { file: u64::MAX, entry: LARGEST, unpacked: LARGEST, entries: 10_000 };

/// Whether the first part of a JSON file begins such a service. `false` when what tells it comes
/// later than `head`.
pub fn begins_as_json_project(head: &str) -> bool {
    head.trim_start().starts_with('{') && ["\"project\"", "\"shows\""].iter().all(|name| head.contains(name))
}

/// Hands each song of the service to `each`, then the service as a playlist, then what stays
/// behind. `file_title` is its name when the file gives none; `until` is asked before each song.
pub fn read_json_project(
    bytes: &[u8],
    file_title: &str,
    names: PartNames,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
) -> Result<(), Reason> {
    let zipped = is_zip(bytes);
    let (text, packed) = if zipped { unpacked(bytes)? } else { (decode_unicode(bytes), Vec::new()) };
    let file = json_value(&text)?;
    drop(text);
    let project = file.get("project").filter(|project| project.is_object()).ok_or(Reason::DocumentDamaged)?;
    let items = project.get("shows").map(list).unwrap_or_default();
    let items = items.get(..MOST_CARRIED_ITEMS).unwrap_or(items);
    // What the list calls each show: the title of one that has none.
    let listed: HashMap<&str, String> = items.iter().rev().map(|item| (id_of(item), name_of(item))).collect();
    let mut tally = Tally::default();
    let mut room = Room::default();
    let with = With { categories: file.get("categories"), names, until };
    for (at, (id, show)) in file.get("shows").into_iter().flat_map(fields).enumerate() {
        if until() {
            return Ok(());
        }
        if at >= MOST_CARRIED_SONGS {
            tally.add(LeftKind::Cut, 1);
            continue;
        }
        let title = listed.get(id.as_str()).filter(|name| !name.is_empty()).cloned().unwrap_or_else(|| short_name(id));
        let song = song_in(show, id, &title, &with, &mut room).unwrap_or_else(|| no_song(id, title));
        if until() {
            return Ok(());
        }
        each(Carried::Song(Box::new(song)));
    }
    let playlist = playlist_of(&file, project, file_title, &mut tally);
    beside(&file, zipped.then_some(packed.as_slice()), &mut tally);
    if until() {
        return Ok(());
    }
    each(Carried::Playlist(playlist));
    tally.done().into_iter().for_each(|left| each(Carried::Left(left)));
    Ok(())
}

/// The JSON in a zipped project, and the names of the other files in it.
fn unpacked(bytes: &[u8]) -> Result<(String, Vec<String>), Reason> {
    let mut text = None;
    let others = RefCell::new(Vec::new());
    let read = for_each_entry(
        bytes,
        &LIMITS,
        |name| {
            if name != DATA && !name.ends_with('/') {
                others.borrow_mut().push(base_name(name).to_owned());
            }
            name == DATA
        },
        |_, data, _| {
            text.get_or_insert_with(|| decode_unicode(&data));
            Ok(())
        },
    );
    read.map_err(|refusal| match refusal {
        ZipRefusal::Damaged | ZipRefusal::Overlap => Reason::DocumentDamaged,
        ZipRefusal::TooMany | ZipRefusal::UnpacksTooMuch => Reason::DocumentTooLarge,
    })?;
    Ok((text.ok_or(Reason::DocumentDamaged)?, others.into_inner()))
}

/// A show that has no slides to read.
fn no_song(id: &str, title: String) -> CarriedSong {
    CarriedSong {
        key: id.to_owned(),
        library: None,
        title,
        song: Err(NoWords::Missing),
        behind: Vec::new(),
        boxes: Vec::new(),
        wordless: Vec::new(),
        left: Vec::new(),
    }
}

/// Counts what the file has beside the service and its songs. `packed`: the names of the files zipped
/// with it.
fn beside(file: &Value, packed: Option<&[String]>, tally: &mut Tally) {
    // The pictures and videos in the zip aren't taken out, whether the list of files names them or not.
    let named: Vec<String> = file.get("files").map(list).unwrap_or_default().iter().map(said).collect();
    let listed: HashSet<&str> = named.iter().map(|path| base_name(path)).collect();
    for name in packed.unwrap_or_default().iter().filter(|name| !listed.contains(name.as_str())) {
        tally.named(LeftKind::Media, name);
    }
    for (name, value) in fields(file) {
        match name.as_str() {
            // (The folder is the playlist's, and the categories are the songs' libraries.)
            "project" | "shows" | "parentFolder" | "categories" => {}
            "overlays" => {
                for (_, overlay) in fields(value) {
                    tally.named(LeftKind::Boxes, &name_of(overlay));
                }
            }
            // (Without a zip the list only names their places on the computer it was made on.)
            "files" if packed.is_none() => {}
            "files" => list(value).iter().for_each(|file| tally.named(LeftKind::Media, base_name(&said(file)))),
            "effects" => tally.add(LeftKind::Movement, how_many(value)),
            "actions" => tally.add(LeftKind::Actions, how_many(value)),
            // How each picture or video is shown, by its place.
            "media" => tally.add(LeftKind::Playback, how_many(value)),
            "tags" => tally.add(LeftKind::Notes, usize::from(filled(value))),
            _ => unknown(name, value, tally),
        }
    }
}

fn playlist_of(file: &Value, project: &Value, file_title: &str, tally: &mut Tally) -> CarriedPlaylist {
    let id = id_of(project);
    let id = if id.len() <= LONGEST_ID { id.to_owned() } else { String::new() };
    let mut playlist = CarriedPlaylist { id, name: name_of(project), ..CarriedPlaylist::default() };
    if playlist.name.is_empty() {
        playlist.name = short_name(file_title);
    }
    let folder = short_name(file.get("parentFolder").and_then(Value::as_str).unwrap_or_default());
    playlist.folders.extend((!folder.is_empty()).then_some(folder));
    let when = |field: &str| project.get(field).and_then(seconds);
    playlist.when = when("modified").or_else(|| when("created"));
    for (field, value) in fields(project) {
        match field.as_str() {
            "name" | "created" | "modified" => {}
            // Its folder by an id, which only the program knows; and how the program keeps track.
            "parent" | "id" | "used" | "deleted" | "archived" | "sectionsCollapsed" | "sectionsLocked"
            | "sourcePath" | "origin" => {}
            "notes" => tally.add(LeftKind::Notes, usize::from(filled(value))),
            "timeline" => tally.add(LeftKind::Playback, usize::from(value.get("actions").is_some_and(filled))),
            "shows" => {
                let items = list(value);
                tally.add(LeftKind::Cut, items.len().saturating_sub(MOST_CARRIED_ITEMS));
                let items = items.iter().take(MOST_CARRIED_ITEMS);
                playlist.items = items.map(|item| playlist_item(item, file, tally)).collect();
            }
            _ => unknown(field, value, tally),
        }
    }
    playlist
}

fn playlist_item(item: &Value, file: &Value, tally: &mut Tally) -> CarriedItem {
    for (field, value) in fields(item) {
        match field.as_str() {
            "id" | "type" | "name" | "layout" | "loop" => {}
            // How the program keeps track of an item.
            "index" | "icon" | "layoutInfo" | "providerItemId" | "providerHash" | "played" => {}
            "scheduleLength" => tally.add(LeftKind::Playback, usize::from(filled(value))),
            "notes" => tally.add(LeftKind::Notes, usize::from(filled(value))),
            "color" => tally.add(LeftKind::Looks, usize::from(filled(value))),
            "muted" | "filter" => tally.add(LeftKind::Playback, usize::from(filled(value))),
            _ => unknown(field, value, tally),
        }
    }
    let id = id_of(item);
    let name = name_of(item);
    let or_file_name = |name: String| if name.is_empty() { short_name(base_name(id)) } else { name };
    let kind = item.get("type").and_then(Value::as_str).filter(|kind| !kind.is_empty()).unwrap_or("show");
    let stays = match kind {
        "show" => {
            let show = file.get("shows").and_then(|shows| shows.get(id));
            let own = show.and_then(|show| show.get("name")).map(said).unwrap_or_default();
            let title = [own, name].into_iter().find(|name| !name.is_empty()).unwrap_or_else(|| short_name(id));
            let arrangement = show.zip(item.get("layout")).and_then(|(show, layout)| order_named(show, layout));
            // It asks for an order that isn't there, or has no name to know it by.
            if arrangement.is_none()
                && show.zip(item.get("layout")).is_some_and(|(show, layout)| asks_other(show, layout))
            {
                tally.named(LeftKind::Unknown, &title);
            }
            return CarriedItem::Song { key: id.to_owned(), title, arrangement };
        }
        "section" | "DIVIDER" => return CarriedItem::Heading(name),
        "image" | "video" => {
            if let Some(path) = path_of(item, "id") {
                let looping = item.get("loop").is_some_and(filled);
                return CarriedItem::Media(CarriedFile {
                    path: path.into(),
                    other: None,
                    name: or_file_name(name),
                    looping,
                });
            }
            LeftKind::Media
        }
        "pdf" | "ppt" | "folder" => LeftKind::Media,
        "audio" => LeftKind::Sounds,
        "overlay" => LeftKind::Boxes,
        "effect" => LeftKind::Movement,
        "player" => LeftKind::WebPages,
        "camera" | "screen" | "ndi" | "omt" | "blackmagic" | "vdo" => LeftKind::Cameras,
        _ => LeftKind::Unknown,
    };
    let name = or_file_name(name);
    tally.named(stays, &name);
    CarriedItem::Other(name)
}

/// The name of the order an item asks for, by its id, when that isn't the show's own.
fn order_named(show: &Value, layout: &Value) -> Option<String> {
    let name = short_name(show.get("layouts")?.get(layout.as_str()?)?.get("name")?.as_str()?);
    (asks_other(show, layout) && !name.is_empty()).then_some(name)
}

/// Whether an item asks for another order than the show's own.
fn asks_other(show: &Value, layout: &Value) -> bool {
    let own = show.get("settings").and_then(|settings| settings.get("activeLayout")).and_then(Value::as_str);
    layout.as_str().is_some_and(|id| !id.is_empty() && own != Some(id))
}

fn id_of(item: &Value) -> &str {
    item.get("id").and_then(Value::as_str).unwrap_or_default()
}

fn name_of(item: &Value) -> String {
    short_name(item.get("name").and_then(Value::as_str).unwrap_or_default())
}

/// A time as seconds since 1970: the program writes thousandths, and one too small to be those is
/// taken for seconds.
fn seconds(value: &Value) -> Option<i64> {
    let time = value.as_i64().filter(|time| *time > 0)?;
    Some(if time > 100_000_000_000 { time / 1_000 } else { time })
}

#[cfg(test)]
mod tests;
