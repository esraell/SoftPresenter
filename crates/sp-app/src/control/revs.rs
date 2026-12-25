//! Revisions: a short word for each kept thing (a song, a playlist, a theme, a screen, a stage
//! layout) that changes whenever the thing does, so a program can tell that what it read is still
//! what is there, and send a change only if it is (`if_rev`).
//!
//! A revision is 16 hexadecimal digits of a hash of the thing's saved form; a playlist's is
//! [`crate::service::Service::rev`], the hash of its items, which a remote page already sends
//! with `--aim`. The lists give each thing's (`songs`, `song info`, `screens`, `stage layouts`,
//! `playlists --rev`, `themes --rev`). A change names what it made, changed or removed in
//! `data.changed`, each `{kind, id, name, rev}` (or `removed: true`), found by comparing the
//! things before and after the command ([`Before`]), so every command says it, whichever handler
//! made the change. Things are named in requests as `KIND:ID`: a song, theme, screen or layout by
//! its id, a playlist by its name (playlists have no other).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use serde_json::{Value, json};
use sp_model::{Presentation, Uuid};

use super::Reply;
use crate::commands::codes::Code;

/// The kinds of thing a revision is kept for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Song,
    Playlist,
    Theme,
    Screen,
    Layout,
}

impl Kind {
    pub(crate) const ALL: [Kind; 5] = [Kind::Song, Kind::Playlist, Kind::Theme, Kind::Screen, Kind::Layout];

    /// The word before the colon in `KIND:ID`, and the `kind` in `data.changed`.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Kind::Song => "song",
            Kind::Playlist => "playlist",
            Kind::Theme => "theme",
            Kind::Screen => "screen",
            Kind::Layout => "layout",
        }
    }

    pub(crate) fn of_word(word: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.word().eq_ignore_ascii_case(word))
    }

    /// The list that gives each thing of the kind with its name and revision.
    fn listed_by(self) -> &'static [&'static str] {
        match self {
            Kind::Song => &["songs"],
            Kind::Playlist => &["playlists", "--rev"],
            Kind::Theme => &["themes", "--rev"],
            Kind::Screen => &["screens"],
            Kind::Layout => &["stage", "layouts"],
        }
    }
}

/// Who sent a request with `if_rev`, for what its refusal may say: a thing's name and revision go
/// only to one that may read things of its kind, by the list that gives them ([`Kind::listed_by`])
/// put to the same decision as when that list is sent. A request that names a kind its sender
/// can't read is refused whatever the revision, and whether or not the thing is there, so a
/// dry run can't be used to find either.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Reader {
    /// The computer's own user: `sp`, the window.
    Computer,
    /// A remote page or a paired device, in its role, come in this way.
    Page { role: crate::remote::policy::Role, via: crate::remote::policy::Via },
    /// An AI assistant, at the level chosen in Settings › AI assistants.
    Assistant { switches: crate::mcp::Switches, full: bool },
}

impl Reader {
    /// Whether it may read the things of a kind, each with its name and revision.
    pub(crate) fn reads(self, kind: Kind) -> bool {
        let words: Vec<String> = kind.listed_by().iter().map(|word| (*word).to_owned()).collect();
        match self {
            Reader::Computer => true,
            Reader::Page { role, via } => crate::remote::policy::refusal_by_coded(role, via, &words).is_none(),
            Reader::Assistant { switches, full } => {
                crate::mcp::policy::decide_at(switches, full, &words, &crate::control::McpCall::default()).is_ok()
            }
        }
    }

    /// The code of a refusal of what it may not name.
    fn refused(self) -> Code {
        match self {
            Reader::Assistant { .. } => Code::RefusedAssistant,
            Reader::Computer | Reader::Page { .. } => Code::RefusedRole,
        }
    }
}

/// The revision of something kept, from its saved form.
pub(crate) fn rev_of<T: serde::Serialize + ?Sized>(saved: &T) -> String {
    format!("{:016x}", super::hash_of(&serde_json::to_string(saved).unwrap_or_default()))
}

/// A screen's revision: from what it is set to, without the size its display was last seen in.
pub(crate) fn screen_rev(screen: &crate::screens::Screen) -> String {
    rev_of(&as_set(screen))
}

fn as_set(screen: &crate::screens::Screen) -> crate::screens::Screen {
    crate::screens::Screen { seen: None, ..screen.clone() }
}

thread_local! {
    /// Each song's revision as last worked out, by the song's id, with the version of the song it
    /// is for. The weak pointer keeps that version's place in memory taken while it is kept, so a
    /// song at the same address is the same version, and its revision is still right.
    static SONG_REVS: RefCell<HashMap<Uuid, (Weak<Presentation>, String)>> = RefCell::new(HashMap::new());
}

/// A song's revision ([`super::song_rev`]), worked out once for each version of the song the app
/// has had: `songs` gives every song's, and a library of thousands mustn't be written out for it
/// each time it is asked.
pub(crate) fn song_rev(song: &Arc<Presentation>) -> String {
    SONG_REVS.with(|revs| {
        let mut revs = revs.borrow_mut();
        if let Some((kept, rev)) = revs.get(&song.id)
            && std::ptr::eq(kept.as_ptr(), Arc::as_ptr(song))
        {
            return rev.clone();
        }
        let rev = super::song_rev(song);
        revs.insert(song.id, (Arc::downgrade(song), rev.clone()));
        rev
    })
}

/// The things as they were before a command, to name in its reply what it changed.
pub(crate) struct Before {
    songs: Vec<Arc<Presentation>>,
    removed: Vec<usize>,
    playlists: Vec<crate::service::Service>,
    themes: Vec<sp_model::Theme>,
    screens: Vec<crate::screens::Screen>,
    layouts: Vec<sp_model::ThemeTemplate>,
}

impl Before {
    /// As if the songs at these places weren't there: they came in a while before the command's
    /// end, while others changed things too, and are its own doing.
    pub(crate) fn without(mut self, songs: &[usize]) -> Before {
        let none = Arc::new(sp_model::parse_song_text("", ""));
        for at in songs {
            if let Some(song) = self.songs.get_mut(*at) {
                *song = Arc::clone(&none);
            }
        }
        self
    }
}

/// What `data.changed` says of one thing: changed or made (with its new revision), or removed.
pub(crate) fn entry(kind: Kind, id: &str, name: &str, rev: Option<String>) -> Value {
    let label = if kind == Kind::Song { "title" } else { "name" };
    match rev {
        Some(rev) => json!({"kind": kind.word(), "id": id, label: name, "rev": rev}),
        None => json!({"kind": kind.word(), "id": id, label: name, "removed": true}),
    }
}

/// The things of one kind that differ between two lists, each by its id: made or changed (with
/// its new revision), then removed.
fn compared<T: PartialEq>(
    kind: Kind,
    before: &[T],
    after: &[T],
    id: impl Fn(&T) -> String,
    name: impl Fn(&T) -> &str,
    rev: impl Fn(&T) -> String,
) -> Vec<Value> {
    let mut found = Vec::new();
    for thing in after {
        let key = id(thing);
        if before.iter().find(|was| id(was) == key).is_none_or(|was| was != thing) {
            found.push(entry(kind, &key, name(thing), Some(rev(thing))));
        }
    }
    for was in before {
        let key = id(was);
        if !after.iter().any(|thing| id(thing) == key) {
            found.push(entry(kind, &key, name(was), None));
        }
    }
    found
}

/// The playlists made, changed or removed between two lists of them, each by its name, as
/// `data.changed` names them: a dry run's preview names them the same way.
pub(crate) fn playlists_changed(before: &[crate::service::Service], after: &[crate::service::Service]) -> Vec<Value> {
    let name = |list: &crate::service::Service| list.name.clone();
    compared(Kind::Playlist, before, after, name, |list| &list.name, crate::service::Service::rev)
}

/// The same of the screens, each by its id: a dry run's preview names them the same way.
pub(crate) fn screens_changed(before: &[crate::screens::Screen], after: &[crate::screens::Screen]) -> Vec<Value> {
    let [before, after] = [before, after].map(|screens| screens.iter().map(as_set).collect::<Vec<_>>());
    compared(Kind::Screen, &before, &after, |screen| screen.id.to_string(), |screen| &screen.name, rev_of)
}

/// The same of the stage layouts, each by its id: one moved in the list is no change of its own.
pub(crate) fn layouts_changed(before: &[sp_model::ThemeTemplate], after: &[sp_model::ThemeTemplate]) -> Vec<Value> {
    compared(Kind::Layout, before, after, |layout| layout.id.to_string(), |layout| &layout.name, rev_of)
}

/// The same of the themes, each by its id.
pub(crate) fn themes_changed(before: &[sp_model::Theme], after: &[sp_model::Theme]) -> Vec<Value> {
    compared(Kind::Theme, before, after, |theme| theme.id.to_string(), |theme| &theme.name, rev_of)
}

/// The songs made, changed or put back since `before` (a version of the song replaced in the
/// show is a change), then those removed. `listed` says which places are songs at all (not a
/// Bible passage the app made).
pub(crate) fn songs_compared(
    before: &[Arc<Presentation>],
    removed_before: &[usize],
    after: &[Arc<Presentation>],
    removed_after: &[usize],
    listed: impl Fn(usize) -> bool,
    rev: impl Fn(&Arc<Presentation>) -> String,
) -> Vec<Value> {
    let mut found = Vec::new();
    for (at, song) in after.iter().enumerate() {
        let replaced = before.get(at).is_none_or(|was| !Arc::ptr_eq(was, song));
        let back = removed_before.contains(&at) && !removed_after.contains(&at);
        if (replaced || back) && listed(at) {
            found.push(entry(Kind::Song, &song.id.to_string(), &song.title, Some(rev(song))));
        }
    }
    for at in removed_after.iter().filter(|at| !removed_before.contains(at)) {
        if let Some(song) = after.get(*at) {
            found.push(entry(Kind::Song, &song.id.to_string(), &song.title, None));
        }
    }
    found
}

/// Puts what was found in `data.changed`, after what the command named itself, leaving out what
/// it named already (the same kind and id).
fn add_changes(reply: &mut Reply, found: Vec<Value>) {
    if found.is_empty() {
        return;
    }
    let mut list = reply.data.get("changed").and_then(Value::as_array).cloned().unwrap_or_default();
    // (An import can have made thousands.)
    let of = |thing: &Value| (thing["kind"].to_string(), thing["id"].to_string());
    let mut named: HashSet<(String, String)> = list.iter().map(of).collect();
    list.extend(found.into_iter().filter(|thing| named.insert(of(thing))));
    reply.put("changed", Value::Array(list));
}

/// What a request's `if_rev` asks: each thing, as `KIND:ID`, and the revision it was read at.
pub(crate) type IfRev = Vec<(String, String)>;

/// The most things one request may name in `if_rev`.
pub(crate) const MOST_IF_REV: usize = 32;

/// `if_rev` as a request carries it (`{"song:ID": "REV", …}`), or the refusal of one of the
/// wrong shape.
pub(crate) fn if_rev_of(value: &Value) -> Result<IfRev, String> {
    let shape = "if_rev is an object of at most 32 things, each \"KIND:ID\": \"REV\", where KIND is song, playlist, theme, screen or layout.";
    let map = value.as_object().filter(|map| map.len() <= MOST_IF_REV).ok_or(shape)?;
    map.iter()
        .map(|(key, rev)| {
            let rev = rev.as_str().filter(|rev| !rev.is_empty() && rev.len() <= 64).ok_or(shape)?;
            Ok((key.clone(), rev.to_owned()))
        })
        .collect()
}

/// `--if-rev KIND:ID=REV` (as often as needed) taken out of `sp`'s words: the words left, and
/// what they asked; an error for one of the wrong shape.
pub(crate) fn if_rev_words(args: Vec<String>) -> Result<(Vec<String>, IfRev), String> {
    let usage = "--if-rev KIND:ID=REV, where KIND is song, playlist, theme, screen or layout, and REV the revision the list gave";
    let mut left = Vec::with_capacity(args.len());
    let mut asked = Vec::new();
    let mut words = args.into_iter();
    while let Some(word) = words.next() {
        if word != "--if-rev" {
            left.push(word);
            continue;
        }
        let given = words.next().ok_or(usage)?;
        // A revision has no `=`: the last one splits it from the thing, whose name may have one.
        let (key, rev) =
            given.rsplit_once('=').filter(|(key, rev)| key.contains(':') && !rev.is_empty()).ok_or(usage)?;
        asked.push((key.to_owned(), rev.to_owned()));
    }
    if asked.len() > MOST_IF_REV {
        return Err(format!("At most {MOST_IF_REV} things can be named with --if-rev."));
    }
    Ok((left, asked))
}

impl crate::App {
    /// The things as they are now, for [`App::name_changes`] once the command has run.
    pub(crate) fn revs_before(&self) -> Before {
        let state = self.running.as_ref().map(|running| &running.home_state);
        Before {
            songs: self.show.presentations().to_vec(),
            removed: state.map(|state| state.removed_songs.clone()).unwrap_or_default(),
            playlists: state.map(|state| state.services.list.clone()).unwrap_or_default(),
            themes: self.themes.clone(),
            screens: state.map(|state| state.screens.clone()).unwrap_or_default(),
            layouts: state.map(|state| state.stage_layouts.clone()).unwrap_or_default(),
        }
    }

    /// Names in the reply's `data.changed` each thing the command made, changed or removed, with
    /// its new revision.
    pub(crate) fn name_changes(&self, before: Before, reply: &mut Reply) {
        let mut found = Vec::new();
        let state = self.running.as_ref().map(|running| &running.home_state);
        let removed = state.map(|state| state.removed_songs.as_slice()).unwrap_or_default();
        found.extend(songs_compared(
            &before.songs,
            &before.removed,
            self.show.presentations(),
            removed,
            |at| !self.app_made(at),
            song_rev,
        ));
        if let Some(state) = state {
            found.extend(playlists_changed(&before.playlists, &state.services.list));
            found.extend(screens_changed(&before.screens, &state.screens));
            found.extend(layouts_changed(&before.layouts, &state.stage_layouts));
        }
        found.extend(themes_changed(&before.themes, &self.themes));
        add_changes(reply, found);
    }

    /// A thing's name and revision now, by its kind and id (a playlist by its name); `None` when
    /// there is no such thing.
    pub(crate) fn rev_now(&self, kind: Kind, id: &str) -> Option<(String, String)> {
        let state = self.running.as_ref().map(|running| &running.home_state);
        let uuid = Uuid::parse_str(id.trim()).ok();
        match kind {
            Kind::Song => {
                let uuid = uuid?;
                let at = (0..self.show.presentations().len())
                    .find(|at| self.show.presentations()[*at].id == uuid && self.is_listed(*at))?;
                let song = &self.show.presentations()[at];
                Some((song.title.clone(), song_rev(song)))
            }
            Kind::Playlist => {
                let list = state?.services.list.iter().find(|list| list.name == id)?;
                Some((list.name.clone(), list.rev()))
            }
            Kind::Theme => {
                let theme = self.themes.iter().find(|theme| Some(theme.id) == uuid)?;
                Some((theme.name.clone(), rev_of(theme)))
            }
            Kind::Screen => {
                let screen = state?.screens.iter().find(|screen| Some(screen.id) == uuid)?;
                Some((screen.name.clone(), screen_rev(screen)))
            }
            Kind::Layout => {
                let layout = state?.stage_layouts.iter().find(|layout| Some(layout.id) == uuid)?;
                Some((layout.name.clone(), rev_of(layout)))
            }
        }
    }

    /// The refusal of a request whose `if_rev` is of the wrong shape, names a kind of thing its
    /// sender can't read, or names a thing that has changed since it was read
    /// ([`App::check_if_rev`]); `None` to carry it out. Checked on the main thread just before the
    /// command is, on every way in.
    pub(crate) fn refused_by_if_rev(&self, asked: Option<&Value>, reader: Reader) -> Option<Reply> {
        match if_rev_of(asked?) {
            Err(shape) => Some(Reply::refused(Code::BadRequest, shape)),
            Ok(asked) => self.check_if_rev(&asked, reader).err(),
        }
    }

    /// Refuses a request whose `if_rev` names a thing that has changed (or gone) since it was
    /// read: `changed`, with `data.moved` (the things, as `KIND:ID`) and `data.current` (each
    /// one's revision now, null when it is gone). Nothing is done then. One that names a kind
    /// `reader` can't read is refused before anything is looked up, with nothing of the thing in
    /// its reply ([`Reader`]).
    pub(crate) fn check_if_rev(&self, asked: &IfRev, reader: Reader) -> Result<(), Reply> {
        let mut named = Vec::with_capacity(asked.len());
        for (key, rev) in asked {
            let Some((kind, id)) = key.split_once(':').and_then(|(kind, id)| Some((Kind::of_word(kind)?, id))) else {
                return Err(Reply::refused(
                    Code::BadRequest,
                    format!(
                        "if_rev can't name {key}: name a thing as KIND:ID, where KIND is song, playlist, theme, screen or layout."
                    ),
                ));
            };
            if !reader.reads(kind) {
                return Err(Reply::refused(
                    reader.refused(),
                    crate::i18n::tf(
                        "control.if_rev.unread",
                        "Nothing was done: what sent this can't read things of the kind {kind}, so its if_rev can't name them.",
                        &[("kind", kind.word())],
                    ),
                ));
            }
            named.push((key, kind, id, rev));
        }
        let mut moved = Vec::new();
        let mut current = serde_json::Map::new();
        let mut names = Vec::new();
        for (key, kind, id, rev) in named {
            let now = self.rev_now(kind, id);
            if now.as_ref().is_some_and(|(_, have)| have == rev) {
                continue;
            }
            moved.push(json!(key));
            current.insert(key.clone(), now.as_ref().map_or(Value::Null, |(_, have)| json!(have)));
            names.push(now.map_or_else(|| key.clone(), |(name, _)| name));
        }
        if moved.is_empty() {
            return Ok(());
        }
        let mut refused = Reply::refused(
            Code::Changed,
            crate::i18n::tf(
                "control.if_rev.moved",
                "{what} changed since it was read, so nothing was done. Read it again, then try once more.",
                &[("what", &names.join(", "))],
            ),
        );
        refused.data = json!({"moved": moved, "current": current});
        Err(refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str) -> Arc<Presentation> {
        Arc::new(sp_model::parse_song_text(title, "[Verse 1]\nWords written for this test"))
    }

    #[test]
    fn a_kind_reads_back_from_its_word() {
        for kind in Kind::ALL {
            assert_eq!(Kind::of_word(kind.word()), Some(kind));
        }
        assert_eq!(Kind::of_word("Song"), Some(Kind::Song));
        assert_eq!(Kind::of_word("timer"), None);
    }

    /// A display seen in another size is nobody's change of its screen.
    #[test]
    fn a_screens_rev_follows_its_settings_and_not_the_size_last_seen() {
        use crate::screens::{Output, Screen, note_seen};
        let picture = sp_model::PictureSize::Width(4.0);
        let mut screens = [Screen {
            last_row: Some(sp_model::LastRow { picture, distance: 10.0 }),
            ..Screen::new("Hall".to_owned(), Output::Window)
        }];
        let before = screens.clone();
        assert_eq!(screen_rev(&screens[0]), rev_of(&screens[0]), "nothing seen yet");
        assert!(note_seen(&mut screens, &[Some((1024, 768))], &[], false));
        assert_eq!(screen_rev(&screens[0]), screen_rev(&before[0]));
        assert!(screens_changed(&before, &screens).is_empty());
        screens[0].last_row = Some(sp_model::LastRow { picture, distance: 12.0 });
        assert_ne!(screen_rev(&screens[0]), screen_rev(&before[0]));
        assert_eq!(screens_changed(&before, &screens).len(), 1);
    }

    /// A song's revision is the same for the same version, worked out once; a new version of the
    /// song (a new allocation, as an edit makes) gets its own.
    #[test]
    fn a_songs_rev_follows_its_version() {
        let river = song("River");
        let first = song_rev(&river);
        assert_eq!(first.len(), 16);
        assert_eq!(song_rev(&river), first);
        assert_eq!(super::super::song_rev(&river), first, "the cache gives what the hash does");
        let mut edited = (*river).clone();
        edited.title = "River (edited)".to_owned();
        let edited = Arc::new(edited);
        assert_ne!(song_rev(&edited), first);
        // The same words in a new allocation hash the same.
        let again = Arc::new((*river).clone());
        assert_eq!(song_rev(&again), first);
    }

    #[test]
    fn songs_replaced_added_and_removed_are_named() {
        let (river, hymn, chant) = (song("River"), song("Hymn"), song("Chant"));
        let before = vec![river.clone(), hymn.clone(), chant.clone()];
        let mut edited = (*hymn).clone();
        edited.title = "Hymn 2".to_owned();
        let after = vec![river.clone(), Arc::new(edited), chant.clone(), song("New")];
        let found = songs_compared(&before, &[], &after, &[2], |_| true, |s| super::super::song_rev(s));
        let titles: Vec<(&str, bool)> =
            found.iter().map(|thing| (thing["title"].as_str().unwrap_or_default(), thing["removed"] == true)).collect();
        assert_eq!(titles, [("Hymn 2", false), ("New", false), ("Chant", true)]);
        assert!(found[0]["rev"].as_str().is_some_and(|rev| rev.len() == 16));
        assert_eq!(found[0]["kind"], "song");
        assert_eq!(found[0]["id"], hymn.id.to_string());
        // A passage the app made isn't a song.
        let found = songs_compared(&before, &[], &after, &[], |at| at != 3, |s| super::super::song_rev(s));
        assert_eq!(found.len(), 1, "{found:?}");
        // Put back (undo of a removal) is a change.
        let found = songs_compared(&before, &[1], &before, &[], |_| true, |s| super::super::song_rev(s));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["title"], "Hymn");
    }

    #[test]
    fn things_of_a_kind_are_compared_by_id() {
        let before = vec![("a", "One", 1), ("b", "Two", 2), ("c", "Three", 3)];
        let after = vec![("a", "One", 1), ("b", "Two", 5), ("d", "Four", 4)];
        let found = compared(Kind::Screen, &before, &after, |t| t.0.to_owned(), |t| t.1, |t| format!("r{}", t.2));
        assert_eq!(
            found,
            vec![
                json!({"kind": "screen", "id": "b", "name": "Two", "rev": "r5"}),
                json!({"kind": "screen", "id": "d", "name": "Four", "rev": "r4"}),
                json!({"kind": "screen", "id": "c", "name": "Three", "removed": true}),
            ]
        );
    }

    #[test]
    fn what_a_command_named_itself_is_not_named_twice() {
        let mut reply = Reply::done("Made River.");
        reply.changed(json!({"kind": "song", "id": "x", "rev": "1"}));
        add_changes(
            &mut reply,
            vec![
                json!({"kind": "song", "id": "x", "rev": "1"}),
                json!({"kind": "playlist", "id": "Sunday", "rev": "2"}),
            ],
        );
        assert_eq!(reply.data["changed"].as_array().map(Vec::len), Some(2));
        // A list's data has nothing added.
        let mut list = Reply::with("", json!(["a"]));
        add_changes(&mut list, vec![json!({"kind": "song", "id": "x"})]);
        assert_eq!(list.data, json!(["a"]));
    }

    #[test]
    fn if_rev_is_read_from_a_request_and_from_words() {
        let asked = if_rev_of(&json!({"song:abc": "0123456789abcdef", "playlist:Sunday": "f"})).unwrap();
        assert_eq!(asked.len(), 2);
        assert!(if_rev_of(&json!(["song:abc"])).is_err());
        assert!(if_rev_of(&json!({"song:abc": 7})).is_err());
        assert!(if_rev_of(&json!({"song:abc": ""})).is_err());
        let many: serde_json::Map<String, Value> = (0..33).map(|n| (format!("song:{n}"), json!("r"))).collect();
        assert!(if_rev_of(&Value::Object(many)).is_err());

        let words = |w: &[&str]| if_rev_words(w.iter().map(|w| (*w).to_owned()).collect());
        let (left, asked) = words(&["slide", "text", "River", "1", "x", "--if-rev", "song:abc=0123"]).unwrap();
        assert_eq!(left, ["slide", "text", "River", "1", "x"]);
        assert_eq!(asked, [("song:abc".to_owned(), "0123".to_owned())]);
        // A playlist's name may hold `=`: the last one splits.
        let (_, asked) = words(&["playlist", "add", "x", "--if-rev", "playlist:A=B=99"]).unwrap();
        assert_eq!(asked, [("playlist:A=B".to_owned(), "99".to_owned())]);
        assert!(words(&["go", "--if-rev"]).is_err());
        assert!(words(&["go", "--if-rev", "song-abc=1"]).is_err());
        assert!(words(&["go", "--if-rev", "song:abc="]).is_err());
        let (left, asked) = words(&["songs"]).unwrap();
        assert_eq!((left.len(), asked.len()), (1, 0));
    }

    /// Who may be told a thing's name and revision in an `if_rev` refusal: whoever may read the
    /// list that gives them, by the same decision as when that list is sent. A device paired to
    /// run the show reads every kind; a room phone reads no screens, a program paired to read no
    /// stage layouts; an assistant below Full control reads songs, playlists and screens.
    #[test]
    fn if_rev_names_only_what_its_sender_may_read() {
        use crate::remote::policy::{Role, Via};
        let page = |role| Reader::Page { role, via: Via::Paired };
        for kind in Kind::ALL {
            assert!(Reader::Computer.reads(kind), "{kind:?}");
            assert!(page(Role::Control).reads(kind), "{kind:?}");
            assert!(page(Role::Buttons).reads(kind), "{kind:?}");
            assert!(!page(Role::Main).reads(kind), "{kind:?}");
            let full = Reader::Assistant { switches: crate::mcp::Switches::default(), full: true };
            assert!(full.reads(kind), "{kind:?}");
            let off = Reader::Assistant { switches: crate::mcp::Switches::default(), full: false };
            assert!(!off.reads(kind), "{kind:?}");
        }
        let room = page(Role::Room);
        assert!(!room.reads(Kind::Screen));
        assert!([Kind::Song, Kind::Playlist, Kind::Theme, Kind::Layout].into_iter().all(|kind| room.reads(kind)));
        let read = page(Role::Read);
        assert!(!read.reads(Kind::Layout));
        assert!([Kind::Song, Kind::Playlist, Kind::Theme, Kind::Screen].into_iter().all(|kind| read.reads(kind)));
        let prepare =
            Reader::Assistant { switches: crate::mcp::Switches { allowed: true, screens: false }, full: false };
        let read_by_prepare: Vec<Kind> = Kind::ALL.into_iter().filter(|kind| prepare.reads(*kind)).collect();
        assert_eq!(read_by_prepare, [Kind::Song, Kind::Playlist, Kind::Screen]);
        assert_eq!(page(Role::Room).refused(), Code::RefusedRole);
        assert_eq!(prepare.refused(), Code::RefusedAssistant);
    }
}
