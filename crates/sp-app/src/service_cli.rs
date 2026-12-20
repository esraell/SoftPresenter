//! Command-line commands for preparing a service: playlists, libraries, songs and slides, and
//! searching the library. Each does what the window's own control does, through the same
//! requests (so a song change can be undone and is saved), and says what changed.

use sp_model::{ObjectKind, Presentation, ShowAction, Transition, TransitionKind};

use crate::commands::codes::Code;
use crate::commands::ids::find as find_by_id;
use crate::control::{Reply, find, numbered};
use crate::i18n::tf;
use crate::service::Item;

/// Puts an item into a playlist (by its place among the playlists) at `slot` without opening it,
/// as the window's drop between two rows does: in the playlist in front, the open item stays open
/// where it now is, and everything that names an item by its place moves down past it
/// ([`crate::home::HomeState::item_put_in`]).
pub(crate) fn put_without_opening(state: &mut crate::home::HomeState, playlist: usize, slot: usize, item: Item) {
    let front = playlist == state.services.front_at();
    if front {
        state.item_picks.check(&state.services);
    }
    if let Some(at) = state.services.place_in(playlist, slot, item)
        && front
    {
        state.item_put_in(at);
    }
}

/// The place of an item of a playlist, named by its number, its title, or its `uid` (from
/// `playlist --json`), which names it exactly wherever it has been moved to.
pub(crate) fn item_in(playlist: &crate::service::Service, typed: &str) -> Result<usize, String> {
    if let Ok(uid) = sp_model::Uuid::parse_str(typed.trim()) {
        return playlist.place_of_uid(uid).ok_or_else(|| {
            let gone = format!("That item is no longer in {}; look again and try once more.", playlist.name);
            crate::control::note_refusal(&gone, Code::NotFound, serde_json::json!({"param": "item"}));
            gone
        });
    }
    let items: Vec<String> = playlist.items.iter().map(|item| item.title().to_owned()).collect();
    // By its title, its number, or the start of its uid (`#3f2a`); several that fit are each
    // named by its uid, which names it exactly.
    find_by_id("item", &items, &playlist.uids(), typed)
        .map_err(|problem| format!("{problem} {} has {} items.", playlist.name, items.len()))
}

/// A song changed by a command on several of its slides (`None`: nothing to change), what to
/// say of it, and each slide changed for `data.changed`.
type SlidesChanged = (Option<Presentation>, String, Vec<serde_json::Value>);

/// `SONG 1,3,5`, `SONG 2-4`, `SONG #ID #ID`: the song and the slides, when the words after the
/// song name several; `None` for one slide, which is found as it always was.
fn several_slides(words: &[String]) -> Option<(String, Vec<crate::commands::ids::Pick>)> {
    let [song, rest @ ..] = words else { return None };
    let rest: Vec<String> = rest.iter().filter(|word| *word != "--yes").cloned().collect();
    let picks = crate::commands::ids::picks(&rest).filter(|picks| crate::commands::ids::names_several(picks))?;
    Some((song.clone(), picks))
}

/// `slide move SONG 1,3,5 to M`: the song, the slides and the place (`None` when what follows
/// "to" is no number), when several slides are named; `None` for one.
fn slides_moving(words: &[String]) -> Option<(String, Vec<crate::commands::ids::Pick>, Option<usize>)> {
    let to = words.iter().rposition(|word| word.eq_ignore_ascii_case("to"))?;
    let (song, picks) = several_slides(&words[..to])?;
    let target = match &words[to + 1..] {
        [place] => place.parse::<usize>().ok(),
        _ => None,
    };
    Some((song, picks, target))
}

/// Slide numbers as a reply says them: 1, 3 and 5.
fn slide_numbers(places: &[usize]) -> String {
    let numbers: Vec<String> = places.iter().map(|at| (at + 1).to_string()).collect();
    match numbers.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => numbers.concat(),
    }
}

/// The song without the slides at `places`; a group left empty goes, as with one.
fn slides_deleted(song: &Presentation, places: &[usize]) -> Result<SlidesChanged, String> {
    let ids: Vec<sp_model::Uuid> = song.slides().map(|(_, slide)| slide.id).collect();
    let mut changed = song.clone();
    for place in places.iter().rev() {
        changed = changed.without_slide(*place).ok_or("That can't be done to those slides.")?;
    }
    let things = places
        .iter()
        .map(|place| serde_json::json!({"kind": "slide", "id": ids[*place], "was": place + 1, "removed": true}))
        .collect();
    Ok((Some(changed), format!("deleted slides {}", slide_numbers(places)), things))
}

/// The song with a copy of each slide at `places`, in their order, after the last of them (as
/// the window's Duplicate puts copies of several), each a slide of its own.
fn slides_copied(song: &Presentation, places: &[usize]) -> Result<SlidesChanged, String> {
    let slides: Vec<sp_model::Slide> =
        places.iter().filter_map(|place| song.slide(*place).map(|(_, slide)| slide.clone())).collect();
    let last = *places.last().ok_or("Which slides?")?;
    let changed = song.with_slides_after(last, &slides).ok_or("That can't be done to those slides.")?;
    let made: Vec<sp_model::Uuid> = changed.slides().skip(last + 1).take(slides.len()).map(|(_, s)| s.id).collect();
    let things = made
        .iter()
        .zip(&slides)
        .enumerate()
        .map(|(k, (id, from))| {
            serde_json::json!({"kind": "slide", "id": id, "number": last + 2 + k, "copy_of": from.id, "made": true})
        })
        .collect();
    let said = format!("copied slides {} after slide {}", slide_numbers(places), last + 1);
    Ok((Some(changed), said, things))
}

/// The song with the slides at `places` moved together, in their order, so the first is at
/// `target` (1-based) and the rest follow it. Each takes the group of the place it lands in,
/// as one slide moved does.
fn slides_moved(song: &Presentation, places: &[usize], target: usize) -> Result<SlidesChanged, String> {
    let count = song.slide_count();
    let most = count + 1 - places.len();
    if !(1..=most).contains(&target) {
        return Err(format!(
            "{} has {count} slides; {} slides moved together go at 1 to {most}.",
            song.title,
            places.len()
        ));
    }
    let staying: Vec<usize> = (0..count).filter(|at| places.binary_search(at).is_err()).collect();
    let ids: Vec<sp_model::Uuid> = song.slides().map(|(_, slide)| slide.id).collect();
    let things: Vec<serde_json::Value> = places
        .iter()
        .enumerate()
        .map(|(k, place)| serde_json::json!({"kind": "slide", "id": ids[*place], "was": place + 1, "number": target + k}))
        .collect();
    let numbers = slide_numbers(places);
    // Beside the slide that stays where the block's first is to land: after the one before
    // that place when the block comes from above it (or the place is the end), else before it.
    let p = target - 1;
    let beside = match staying.get(p) {
        _ if staying.is_empty() => None,
        Some(_) if places[0] < p => Some((staying[p - 1], true)),
        Some(here) => Some((*here, false)),
        None => Some((staying[p - 1], true)),
    };
    match beside.and_then(|(to, after)| song.with_slides_moved(places, to, after)) {
        Some((moved, _)) => Ok((Some(moved), format!("moved slides {numbers} to {target}"), things)),
        None => Ok((None, format!("slides {numbers} are there already"), Vec::new())),
    }
}

/// Splits `words … KEYWORD more words` at the last KEYWORD: the words before it and after.
fn split_at_word<'a>(words: &'a [String], keyword: &str) -> (&'a [String], Option<String>) {
    match words.iter().rposition(|w| w.eq_ignore_ascii_case(keyword)) {
        Some(at) if at + 1 < words.len() => (&words[..at], Some(words[at + 1..].join(" "))),
        _ => (words, None),
    }
}

/// The destination in a chooser section, from a one-based place or up/down.
fn chooser_destination(from: usize, count: usize, typed: &str) -> Result<usize, String> {
    let to = match typed.to_ascii_lowercase().as_str() {
        "up" => from,
        "down" => from + 2,
        _ => typed.parse().map_err(|_| format!("Give a place from 1 to {count}, up or down."))?,
    };
    if (1..=count).contains(&to) {
        Ok(to - 1)
    } else {
        Err(format!("There is no place {to}; give a place from 1 to {count}."))
    }
}

/// A direction typed among a transition's words: `from-left` (`from_left`, `fromleft`), `from
/// left` or `left`, and the same for right, top and bottom. The words left, and the direction.
pub(crate) fn direction_typed(words: &[String]) -> Result<(Vec<String>, Option<sp_model::Direction>), String> {
    use sp_model::Direction;
    let side = |word: &str| match word {
        "left" => Some(Direction::FromLeft),
        "right" => Some(Direction::FromRight),
        "top" => Some(Direction::FromTop),
        "bottom" => Some(Direction::FromBottom),
        _ => None,
    };
    let (mut rest, mut found) = (Vec::new(), None);
    let mut at = 0;
    while at < words.len() {
        let word = words[at].to_lowercase().replace(['_', '-'], "");
        let next = words.get(at + 1).map(|word| word.to_lowercase());
        let (direction, took) = match (word.as_str(), next.as_deref().and_then(side)) {
            ("from", Some(direction)) => (Some(direction), 2),
            _ => (word.strip_prefix("from").and_then(side).or_else(|| side(&word)), 1),
        };
        match direction {
            Some(_) if found.is_some() => return Err("Give a transition one direction.".to_owned()),
            Some(direction) => found = Some(direction),
            None => rest.push(words[at].clone()),
        }
        at += if direction.is_some() { took } else { 1 };
    }
    Ok((rest, found))
}

/// A transition as typed: a kind's name ("dissolve", "fade black", "push"), a direction for the
/// kinds that move, and seconds, or "none" for the theme's (or the show's) own. Set in place of
/// `was`, a direction not typed is the one `was` has, as the window's picker keeps it when
/// another kind is chosen. A direction typed for a kind that doesn't move is refused.
pub fn parse_transition(words: &[String], was: Option<Transition>) -> Result<Option<Transition>, String> {
    let (words, direction) = direction_typed(words)?;
    let words = words.as_slice();
    let seconds = words.last().and_then(|w| w.trim_end_matches('s').parse::<f32>().ok());
    let name_words = if seconds.is_some() { &words[..words.len() - 1] } else { words };
    let typed: String = name_words.join("").to_lowercase().replace(['_', '-', ' '], "");
    if typed == "none" || typed == "off" {
        if direction.is_some() {
            return Err("No transition takes no direction.".to_owned());
        }
        return Ok(None);
    }
    let kinds = TransitionKind::ALL;
    let kind =
        kinds.iter().find(|kind| kind.name().to_lowercase().replace(' ', "") == typed).copied().ok_or_else(|| {
            format!(
                "{} isn't a transition. They are: {}, or none.",
                name_words.join(" "),
                kinds.iter().map(|kind| kind.name()).collect::<Vec<_>>().join(", ")
            )
        })?;
    let seconds = seconds.unwrap_or(if kind == TransitionKind::Cut { 0.0 } else { 0.4 });
    if !(0.0..=5.0).contains(&seconds) {
        return Err(format!("A transition takes 0 to 5 seconds, not {seconds}."));
    }
    if direction.is_some() && !kind.has_direction() {
        let moving: Vec<_> =
            TransitionKind::ALL.iter().filter(|kind| kind.has_direction()).map(|kind| kind.name()).collect();
        return Err(format!("{} doesn't move in a direction; these do: {}.", kind.name(), moving.join(", ")));
    }
    let direction = direction.or(was.map(|was| was.direction)).unwrap_or_default();
    Ok(Some(Transition { kind, seconds, direction }))
}

/// A transition in words: "Push 0.6s, from left", "Dissolve 0.4s", or none.
pub(crate) fn transition_words(transition: Option<&Transition>) -> String {
    transition.map_or_else(
        || "none (the theme's)".to_owned(),
        |t| {
            let mut words = format!("{} {:.1}s", t.kind.name(), t.seconds);
            if t.kind.has_direction() {
                words.push_str(&format!(", {}", t.direction.name().to_lowercase()));
            }
            words
        },
    )
}

/// What a playlist item was found to be in the library, the media bin or the media playlists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Found {
    /// A song: its id, and its number in `sp songs` (none for one deleted while in use).
    Song { id: sp_model::Uuid, number: Option<usize> },
    /// The VoxLive item, which isn't among the songs.
    VoxLive,
    /// A picture or video in the media bin: its number there.
    Media { number: usize, video: bool },
    /// A media playlist: its number in `sp media-playlist`.
    MediaPlaylist { number: usize },
    /// Nothing to find (a header, a passage, a placeholder), or the song, picture, video or
    /// media playlist has gone.
    Nothing,
}

/// A playlist item in words, in the language set: its line ("Bars.mp4 (video)"), its kind, and
/// whether what it names has gone. `sp` lists it in English ([`item_entry`]); a remote page is
/// sent it in the window's language ([`item_text`]).
fn item_line(item: &Item, found: &Found) -> (String, &'static str, bool) {
    let title = item.title();
    let with = [("title", title)];
    match (item, found) {
        (Item::Header { name }, _) => (format!("— {name} —"), "header", false),
        (Item::Song { .. }, Found::VoxLive) => (title.to_owned(), "voxlive", false),
        (Item::Song { .. }, Found::Song { .. }) => (title.to_owned(), "song", false),
        (Item::Song { .. }, _) => (tf("remote.item.missing", "{title} (missing)", &with), "song", true),
        (Item::Passage(_), _) => (title.to_owned(), "passage", false),
        (Item::Media { .. }, Found::Media { video: true, .. }) => {
            (tf("remote.item.video", "{title} (video)", &with), "media", false)
        }
        (Item::Media { .. }, Found::Media { .. }) => {
            (tf("remote.item.picture", "{title} (picture)", &with), "media", false)
        }
        (Item::Media { .. }, _) => {
            (tf("remote.item.media_missing", "{title} (missing picture or video)", &with), "media", true)
        }
        (Item::MediaPlaylist { .. }, Found::MediaPlaylist { .. }) => {
            (tf("remote.item.media_playlist", "{title} (media playlist)", &with), "media_playlist", false)
        }
        (Item::MediaPlaylist { .. }, _) => (
            tf("remote.item.media_playlist_missing", "{title} (missing media playlist)", &with),
            "media_playlist",
            true,
        ),
        (Item::Placeholder { .. }, _) => {
            (tf("remote.item.placeholder", "{title} (placeholder)", &with), "placeholder", false)
        }
    }
}

/// A playlist item's line as a remote page is sent it: in the language set.
pub(crate) fn item_text(item: &Item, found: &Found) -> String {
    item_line(item, found).0
}

/// One playlist item as `playlist [NAME]` lists it: its line, and the same as data, with its
/// number in the playlist, its kind, its title as the playlist shows it, and what it was found
/// to be. `text` is the line, as the JSON gave it before it had the rest. Always in English, as
/// the command line is ([`item_text`] is the window's language, for a page).
pub(crate) fn item_entry(number: usize, item: &Item, found: &Found) -> (String, serde_json::Value) {
    let title = item.title();
    let (line, kind, missing) = crate::i18n::with_language(crate::i18n::Language::English, || item_line(item, found));
    let mut data = serde_json::json!({
        "item": number, "kind": kind, "title": title, "missing": missing, "text": line,
    });
    match (item, found) {
        (Item::Song { .. }, Found::Song { id, number }) => {
            data["id"] = serde_json::json!(id);
            data["number"] = serde_json::json!(number);
        }
        (Item::Song { .. }, Found::VoxLive) => {
            data["id"] = serde_json::Value::Null;
            data["number"] = serde_json::Value::Null;
        }
        // A song that has gone keeps the id it was named by, where it was named by one.
        (Item::Song { key, .. }, _) => {
            data["id"] = serde_json::json!(sp_model::Uuid::parse_str(key).ok());
            data["number"] = serde_json::Value::Null;
        }
        (Item::Passage(saved), _) => {
            data["bibles"] = serde_json::json!(saved.rows.iter().map(|row| row.bible.clone()).collect::<Vec<_>>());
        }
        (Item::Media { .. }, Found::Media { number, video }) => {
            data["number"] = serde_json::json!(number);
            data["media_type"] = serde_json::json!(if *video { "video" } else { "picture" });
        }
        (Item::MediaPlaylist { .. }, Found::MediaPlaylist { number }) => data["number"] = serde_json::json!(number),
        (Item::Media { .. } | Item::MediaPlaylist { .. }, _) => data["number"] = serde_json::Value::Null,
        _ => {}
    }
    (line, data)
}

impl crate::App {
    /// A presentation's number in `sp songs`, from 1: none for a Bible passage, the VoxLive
    /// item, or a song deleted while it was in use.
    pub(crate) fn song_number(&self, at: usize) -> Option<usize> {
        self.is_listed(at).then(|| (0..at).filter(|index| self.is_listed(*index)).count() + 1)
    }

    /// Whether `sp songs` lists a presentation: not a Bible passage, the VoxLive item, or a
    /// song deleted while it was in use.
    pub(crate) fn is_listed(&self, at: usize) -> bool {
        let removed = self.running.as_ref().is_some_and(|r| r.home_state.removed_songs.contains(&at));
        at < self.show.presentations().len() && !self.app_made(at) && !removed
    }

    /// What a playlist item was found to be: its song, picture, video or media playlist.
    pub(crate) fn found(&self, item: &Item) -> Found {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Found::Nothing };
        match item {
            Item::Song { key, .. } => match crate::studio::playlist_song(&self.show, state, key) {
                Some(at) if at == self.voxlive_slot => Found::VoxLive,
                Some(at) => Found::Song { id: self.show.presentations()[at].id, number: self.song_number(at) },
                None => Found::Nothing,
            },
            Item::Media { id, .. } => match self.show.media().iter().position(|media| media.id == *id) {
                Some(at) => Found::Media { number: at + 1, video: crate::media::is_video(&self.show.media()[at].path) },
                None => Found::Nothing,
            },
            Item::MediaPlaylist { id, .. } => match state.media_playlists.iter().position(|p| p.id == *id) {
                Some(at) => Found::MediaPlaylist { number: at + 1 },
                None => Found::Nothing,
            },
            Item::Passage(_) | Item::Header { .. } | Item::Placeholder { .. } => Found::Nothing,
        }
    }

    /// `playlist [NAME]`: a playlist's items, as lines and as data. `for_page`: each item's
    /// `text` in the window's language, as a remote page is sent it (`sp` has it in English).
    pub(crate) fn playlist_listing(&self, list: usize, for_page: bool) -> (Vec<String>, Vec<serde_json::Value>) {
        let Some(playlist) = self.running.as_ref().and_then(|r| r.home_state.services.list.get(list)) else {
            return (Vec::new(), Vec::new());
        };
        let uids = playlist.uids();
        playlist
            .items
            .iter()
            .enumerate()
            .map(|(at, item)| {
                let found = self.found(item);
                let (line, mut data) = item_entry(at + 1, item, &found);
                data["uid"] = serde_json::json!(uids[at]);
                if for_page {
                    data["text"] = serde_json::json!(item_text(item, &found));
                }
                (line, data)
            })
            .unzip()
    }

    /// The playlist a name stands for, or the one in front (for other command modules).
    pub(crate) fn playlist_at_for_cli(&self, typed: Option<&str>) -> Result<usize, String> {
        self.playlist_at(typed)
    }

    /// The playlist a name stands for, or the one in front.
    fn playlist_at(&self, typed: Option<&str>) -> Result<usize, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        match typed {
            Some(typed) => {
                let names: Vec<String> = state.services.list.iter().map(|p| p.name.clone()).collect();
                find("playlist", &names, typed)
            }
            None => Ok(state.services.front_at()),
        }
    }

    /// `playlist new|rename|delete|remove|move|header …`; `None` for a word that isn't one of them.
    pub(crate) fn ctl_playlist_change(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "new" => self.playlist_new(&words.join(" ")),
            "go" => self.playlist_go(words),
            "rename" => {
                let (old, new) = split_at_word(words, "to");
                match new {
                    Some(new) => self.playlist_rename(&old.join(" "), &new),
                    None => Err("playlist rename OLD to NEW".to_owned()),
                }
            }
            "delete" => self.playlist_delete(words),
            // `playlist remove ITEM|1,3|2-4|#ID… [from PLAYLIST]`: several go together.
            "remove" => {
                let (item, list) = split_at_word(words, "from");
                self.playlist_remove(item, list.as_deref())
            }
            "move" => {
                let (head, list) = split_at_word(words, "in");
                let (item, to) = split_at_word(head, "to");
                if let Some(to) = to {
                    match to.parse::<usize>() {
                        Ok(to) => self.playlist_move(item, to, list.as_deref()),
                        Err(_) => Err("playlist move ITEM to N [in PLAYLIST]".to_owned()),
                    }
                } else {
                    self.chooser_move(words, true)
                }
            }
            // `playlist header|media|media-playlist|placeholder|passage NAME [at N] [in PLAYLIST]`
            // "in" names a playlist only when one is called that, and "at" a place only when a
            // number follows, so either can be part of the name ("Live at Church.mp4").
            "header" | "media" | "media-playlist" | "placeholder" | "passage" => {
                let (mut head, mut list) = split_at_word(words, "in");
                if list.as_deref().is_some_and(|typed| self.playlist_at(Some(typed)).is_err()) {
                    (head, list) = (words, None);
                }
                let (text, at) = match split_at_word(head, "at") {
                    (text, Some(at)) if at.parse::<usize>().is_ok() => (text, at.parse::<usize>().ok()),
                    _ => (head, None),
                };
                if word == "passage" {
                    self.playlist_passage(&text.join(" "), at, list.as_deref())
                } else {
                    self.playlist_put(&word, &text.join(" "), at, list.as_deref())
                }
            }
            // `playlist fill PLACEHOLDER with SONG | with media ITEM [in PLAYLIST]`
            "fill" => {
                let (head, list) = split_at_word(words, "in");
                match split_at_word(head, "with") {
                    (place, Some(with)) if !place.is_empty() => {
                        self.playlist_fill(&place.join(" "), &with, list.as_deref())
                    }
                    _ => Err("playlist fill PLACEHOLDER with SONG | with media ITEM [in PLAYLIST]".to_owned()),
                }
            }
            // `playlist item N show-with NAME|usual [--keep] [in PLAYLIST]`
            "item" => self.playlist_show_with(words),
            _ => return None,
        };
        Some(result)
    }

    fn playlist_new(&mut self, name: &str) -> Result<Reply, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("playlist new NAME".to_owned());
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if state.services.list.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
            return Err(format!("There is a playlist called {name} already."));
        }
        state.services.list.push(crate::service::Service {
            name: name.to_owned(),
            items: Vec::new(),
            uids: Default::default(),
            origin: None,
        });
        state.services.changed = true;
        Ok(Reply::done(format!("Made the playlist {name}.")))
    }

    fn playlist_rename(&mut self, old: &str, new: &str) -> Result<Reply, String> {
        let at = self.playlist_at(Some(old))?;
        let new = new.trim();
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if new.is_empty() {
            return Err("playlist rename OLD to NEW".to_owned());
        }
        if state.services.list.iter().enumerate().any(|(i, p)| i != at && p.name.eq_ignore_ascii_case(new)) {
            return Err(format!("There is a playlist called {new} already."));
        }
        let was = std::mem::replace(&mut state.services.list[at].name, new.to_owned());
        state.services.changed = true;
        Ok(Reply::done(format!("Renamed the playlist {was} to {new}.")))
    }

    /// At once, as in the window: `sp undo` puts it back (an old --yes is let by).
    fn playlist_delete(&mut self, words: &[String]) -> Result<Reply, String> {
        let name: Vec<String> = words.iter().filter(|w| *w != "--yes").cloned().collect();
        let at = self.playlist_at(Some(&name.join(" ")))?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let title = state.services.list[at].name.clone();
        // Deleted where it is: the playlist in front stays in front, unless it is this one.
        if !state.delete_playlist(at) {
            return Err(format!("{title} is the only playlist; there is always one."));
        }
        Ok(Reply::done(format!("Deleted the playlist {title}; its songs stay in the library.")))
    }

    /// The places of the items the words name in a playlist: several (`1,3,5`, `2-4`, `#ID`s),
    /// each found before anything changes, so one that isn't there refuses them all; or one,
    /// by its number, title or id, as [`item_in`] finds it. In the playlist's order, each once.
    fn playlist_items(&self, list: usize, typed: &[String]) -> Result<Vec<usize>, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let playlist = &state.services.list[list];
        match crate::commands::ids::picks(typed).filter(|picks| crate::commands::ids::names_several(picks)) {
            Some(picks) => {
                let titles: Vec<String> = playlist.items.iter().map(|item| item.title().to_owned()).collect();
                crate::commands::ids::resolve("item", &titles, &playlist.uids(), &picks).map_err(|problem| {
                    format!("{problem} {} has {} items; nothing was changed.", playlist.name, titles.len())
                })
            }
            None => item_in(playlist, &typed.join(" ")).map(|at| vec![at]),
        }
    }

    fn playlist_remove(&mut self, item: &[String], list: Option<&str>) -> Result<Reply, String> {
        let at = self.playlist_at(list)?;
        let which = self.playlist_items(at, item)?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let uids = state.services.list[at].uids();
        // The open item of the playlist in front stays open, unless it is one taken out; `sp
        // undo` puts them all back at once.
        let gone = state.take_out_items(at, &which);
        let name = state.services.list[at].name.clone();
        let titles: Vec<&str> = gone.iter().map(|(_, item)| item.title()).collect();
        let mut reply = Reply::done(match titles.as_slice() {
            [one] => format!("Took {one} out of {name}."),
            many => format!("Took {} items out of {name}: {}.", many.len(), many.join(", ")),
        });
        for (place, item) in &gone {
            reply.changed(serde_json::json!({
                "kind": "item", "id": uids.get(*place), "title": item.title(), "playlist": name,
                "was": place + 1, "removed": true,
            }));
        }
        Ok(reply)
    }

    fn playlist_move(&mut self, item: &[String], to: usize, list: Option<&str>) -> Result<Reply, String> {
        let at = self.playlist_at(list)?;
        let which = self.playlist_items(at, item)?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let playlist = &state.services.list[at];
        let count = playlist.items.len();
        // Several move together, in their order: the first to the place given.
        let last = count + 1 - which.len();
        if !(1..=last).contains(&to) {
            return Err(match which.len() {
                1 => format!("{} has {count} items; there is no place {to}.", playlist.name),
                n => format!("{} has {count} items; {n} items moved together go at 1 to {last}.", playlist.name),
            });
        }
        let name = playlist.name.clone();
        let uids = playlist.uids();
        let titles: Vec<String> = which.iter().map(|place| playlist.items[*place].title().to_owned()).collect();
        // In the playlist in front, the open item stays open wherever it now is, and the item on
        // screen (a song it has twice: the copy) is still known as itself.
        match which.as_slice() {
            [one] => state.move_items_with(|services| services.move_to(at, *one, to - 1)),
            several => state.move_items_with(|services| services.move_block_to(at, several, to - 1)),
        };
        crate::applog::event("playlist", &crate::service::moved_words(&which, to - 1, count));
        let mut reply = Reply::done(match titles.as_slice() {
            [one] => format!("Moved {one} to place {to} in {name}."),
            many => format!(
                "Moved {} items to places {to} to {} in {name}: {}.",
                many.len(),
                to + many.len() - 1,
                many.join(", ")
            ),
        });
        for (k, (place, title)) in which.iter().zip(&titles).enumerate() {
            reply.changed(serde_json::json!({
                "kind": "item", "id": uids.get(*place), "title": title, "playlist": name,
                "was": place + 1, "number": to + k,
            }));
        }
        Ok(reply)
    }

    /// Puts a header, a picture or video from the media bin, a media playlist or a placeholder
    /// into a playlist, at a place (or at the end).
    fn playlist_put(&mut self, kind: &str, text: &str, at: Option<usize>, list: Option<&str>) -> Result<Reply, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err(format!("playlist {kind} NAME [at N] [in PLAYLIST]"));
        }
        let (item, what) = match kind {
            "media" => {
                let media = &self.show.media()[crate::control::find_media(self.show.media(), text)?];
                let what = if crate::media::is_video(&media.path) { "video" } else { "picture" };
                (Item::Media { id: media.id, name: media.name.clone() }, what)
            }
            "media-playlist" => {
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let names: Vec<String> = state.media_playlists.iter().map(|playlist| playlist.name.clone()).collect();
                let ids: Vec<sp_model::Uuid> = state.media_playlists.iter().map(|playlist| playlist.id).collect();
                let playlist = &state.media_playlists[find_by_id("media playlist", &names, &ids, text)?];
                (Item::MediaPlaylist { id: playlist.id, name: playlist.name.clone() }, "media playlist")
            }
            "placeholder" => (Item::Placeholder { name: text.to_owned() }, "placeholder"),
            _ => (Item::Header { name: text.to_owned() }, "header"),
        };
        let list = self.playlist_at(list)?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let playlist = &state.services.list[list];
        let place = at.unwrap_or(playlist.items.len() + 1);
        if !(1..=playlist.items.len() + 1).contains(&place) {
            return Err(format!(
                "{} has {} items; a {what} can go at 1 to {}.",
                playlist.name,
                playlist.items.len(),
                playlist.items.len() + 1
            ));
        }
        let (title, name) = (item.title().to_owned(), playlist.name.clone());
        put_without_opening(state, list, place - 1, item);
        Ok(Reply::done(format!("Put the {what} {title} at place {place} in {name}.")))
    }

    /// Puts a Bible passage into a playlist, at a place (or at the end), as `bible REF --add`
    /// keeps one (the Bible page's translations and options, named in the language typed), but
    /// leaving the Bible page as it is. One the playlist has already goes in again (read again
    /// later in the service), and the reply says so.
    fn playlist_passage(&mut self, typed: &str, at: Option<usize>, list: Option<&str>) -> Result<Reply, String> {
        let typed = typed.trim();
        if typed.is_empty() {
            return Err("playlist passage REFERENCE [at N] [in PLAYLIST]".to_owned());
        }
        if let Some(problem) = self.bible_reference_problem(typed) {
            return Err(problem);
        }
        let list = self.playlist_at(list)?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let (_, saved) = state.bible.passage_typed(typed)?;
        let item = Item::Passage(saved);
        let title = item.title().to_owned();
        let name = state.services.list[list].name.clone();
        let was = state.services.place_of(list, &item);
        let count = state.services.list[list].items.len();
        let place = at.unwrap_or(count + 1);
        if !(1..=count + 1).contains(&place) {
            return Err(format!("{name} has {count} items; a passage can go at 1 to {}.", count + 1));
        }
        put_without_opening(state, list, place - 1, item);
        Ok(Reply::done(match was {
            // Where the one there already is now, with this one put in.
            Some(was) => {
                let was = if was + 1 >= place { was + 2 } else { was + 1 };
                format!("Put {title} at place {place} in {name}; it is at place {was} too.")
            }
            None => format!("Put {title} at place {place} in {name}."),
        }))
    }

    /// Fills a placeholder with a song, or with a picture or video from the media bin (`media
    /// ITEM`), as dropping one on it does.
    fn playlist_fill(&mut self, place: &str, with: &str, list: Option<&str>) -> Result<Reply, String> {
        let list = self.playlist_at(list)?;
        let at = {
            let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
            let items: Vec<String> =
                state.services.list[list].items.iter().map(|item| item.title().to_owned()).collect();
            find_by_id("placeholder", &items, &state.services.list[list].uids(), place)?
        };
        let item = match with.trim().strip_prefix("media ") {
            Some(media) => {
                let media = &self.show.media()[crate::control::find_media(self.show.media(), media)?];
                Item::Media { id: media.id, name: media.name.clone() }
            }
            None => {
                let song = self.find_song(with)?;
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let key = state.song_keys.get(song).cloned().ok_or("That song is gone.")?;
                let title = self.show.presentations().get(song).map(|found| found.title.clone()).unwrap_or_default();
                Item::song(key, title)
            }
        };
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let shown = state.services.current;
        let playlist = &state.services.list[list];
        let Some(Item::Placeholder { name: placeholder }) = playlist.items.get(at).cloned() else {
            let title = playlist.items.get(at).map(|item| item.title().to_owned()).unwrap_or_default();
            return Err(format!("{title} isn't a placeholder; only a placeholder can be filled."));
        };
        let name = playlist.name.clone();
        let title = item.title().to_owned();
        // A song it has elsewhere already goes in all the same (sung again), and the one there
        // stays where it is; the reply says where.
        let was = state.services.place_of(list, &item).filter(|was| *was != at);
        // In the playlist in front it becomes the open item, as a drop on it does; in another,
        // the open item of the one in front stays.
        if list == shown {
            state.services.fill(at, item);
        } else {
            state.services.fill_in(list, at, item);
        }
        let filled = format!("Filled the placeholder {placeholder} in {name} with {title}");
        Ok(Reply::done(match was {
            Some(was) => format!("{filled}; it is at place {} too.", was + 1),
            None => format!("{filled}."),
        }))
    }

    /// `library new|rename|delete|add|remove …`; `None` for a word that isn't one of them.
    pub(crate) fn ctl_library_change(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "new" => self.library_new(&words.join(" ")),
            "rename" => match split_at_word(words, "to") {
                (old, Some(new)) => self.library_rename(&old.join(" "), &new),
                _ => Err("library rename OLD to NEW".to_owned()),
            },
            "delete" => self.library_delete(words),
            "move" => self.chooser_move(words, false),
            "add" => match split_at_word(words, "to") {
                (songs, Some(library)) if !songs.is_empty() => self.library_add(songs, &library),
                _ => Err("library add SONG… to LIBRARY   (put a name with spaces in quotes)".to_owned()),
            },
            "remove" => match split_at_word(words, "from") {
                (songs, Some(library)) if !songs.is_empty() => self.library_remove(songs, &library),
                _ => Err("library remove SONG… from LIBRARY".to_owned()),
            },
            _ => return None,
        };
        Some(result)
    }

    fn library_index(&self, typed: &str) -> Result<usize, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let names: Vec<String> = state.libraries.iter().map(|l| l.name.clone()).collect();
        let ids: Vec<sp_model::Uuid> = state.libraries.iter().map(|l| l.id).collect();
        find_by_id("library", &names, &ids, typed)
    }

    fn chooser_move(&mut self, words: &[String], playlist: bool) -> Result<Reply, String> {
        let kind = if playlist { "playlist" } else { "library" };
        let Some((place, name)) = words.split_last().filter(|(_, name)| !name.is_empty()) else {
            return Err(format!("{kind} move NAME|NUMBER PLACE|up|down"));
        };
        let typed = name.join(" ");
        let from = if playlist { self.playlist_at(Some(&typed))? } else { self.library_index(&typed)? };
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let (name, count) = if playlist {
            (state.services.list[from].name.clone(), state.services.list.len())
        } else {
            (state.libraries[from].name.clone(), state.libraries.len())
        };
        let to = chooser_destination(from, count, place)?;
        if playlist {
            state.move_playlist(from, to);
        } else {
            state.move_library(from, to);
        }
        Ok(Reply::done(format!("Moved the {kind} {name} to place {}.", to + 1)))
    }

    fn library_new(&mut self, name: &str) -> Result<Reply, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("library new NAME".to_owned());
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if state.libraries.iter().any(|l| l.name.eq_ignore_ascii_case(name)) {
            return Err(format!("There is a library called {name} already."));
        }
        state.libraries.push(crate::libraries::Library::new(name.to_owned()));
        state.libraries_changed = true;
        Ok(Reply::done(format!("Made the library {name}.")))
    }

    fn library_rename(&mut self, old: &str, new: &str) -> Result<Reply, String> {
        let at = self.library_index(old)?;
        let new = new.trim();
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if new.is_empty()
            || state.libraries.iter().enumerate().any(|(i, l)| i != at && l.name.eq_ignore_ascii_case(new))
        {
            return Err(format!("There is a library called {new} already (or no new name was given)."));
        }
        let was = std::mem::replace(&mut state.libraries[at].name, new.to_owned());
        state.libraries_changed = true;
        Ok(Reply::done(format!("Renamed the library {was} to {new}.")))
    }

    /// At once, as in the window: `sp undo` puts it back (an old --yes is let by).
    fn library_delete(&mut self, words: &[String]) -> Result<Reply, String> {
        let name: Vec<String> = words.iter().filter(|w| *w != "--yes").cloned().collect();
        let at = self.library_index(&name.join(" "))?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let (id, title) = (state.libraries[at].id, state.libraries[at].name.clone());
        state.delete_library(id);
        Ok(Reply::done(format!("Deleted the library {title}; its presentations stay in All Presentations.")))
    }

    fn library_add(&mut self, songs: &[String], library: &str) -> Result<Reply, String> {
        let at = self.library_index(library)?;
        let mut keys = Vec::new();
        for typed in songs {
            let index = self.find_song_as_is(typed)?;
            let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
            let key = state.song_keys.get(index).cloned().ok_or("That song can't go in a library.")?;
            keys.push((key, self.show.presentations()[index].title.clone()));
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let into = &mut state.libraries[at];
        let (mut added, mut there) = (Vec::new(), Vec::new());
        for (key, title) in keys {
            if into.has(&key) {
                there.push(title);
            } else {
                into.songs.push(key);
                added.push(title);
            }
        }
        let name = into.name.clone();
        state.libraries_changed |= !added.is_empty();
        let mut text = match added.as_slice() {
            [] => format!("Nothing added to {name}."),
            many => format!("Added to {name}: {}.", many.join(", ")),
        };
        if !there.is_empty() {
            text.push_str(&format!(" In it already: {}.", there.join(", ")));
        }
        if added.is_empty() { Err(text) } else { Ok(Reply::done(text)) }
    }

    fn library_remove(&mut self, songs: &[String], library: &str) -> Result<Reply, String> {
        let at = self.library_index(library)?;
        let mut removed = Vec::new();
        for typed in songs {
            let index = self.find_song_as_is(typed)?;
            let title = self.show.presentations()[index].title.clone();
            let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
            let key = state.song_keys.get(index).cloned().unwrap_or_default();
            let from = &mut state.libraries[at];
            if from.has(&key) {
                from.songs.retain(|have| *have != key);
                removed.push(title);
            } else {
                return Err(format!("{title} isn't in {}.", from.name));
            }
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        state.libraries_changed = true;
        Ok(Reply::done(format!("Took out of {}: {}.", state.libraries[at].name, removed.join(", "))))
    }

    /// `song rename|duplicate|theme|transition|info …`; `None` for a word that isn't one of them.
    pub(crate) fn ctl_song_change(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "rename" => match split_at_word(words, "to") {
                (song, Some(title)) => self.song_rename(&song.join(" "), &title),
                _ => Err("song rename SONG to TITLE".to_owned()),
            },
            "duplicate" => {
                let mut words = words.to_vec();
                match crate::one_step_cli::take_import_options(&mut words) {
                    Ok(options) if options.name.is_none() && options.theme.is_none() => {
                        let (song, title) = split_at_word(&words, "as");
                        self.song_duplicate(&song.join(" "), title.as_deref(), options.playlist.as_deref(), options.at)
                    }
                    Ok(_) => Err("song duplicate SONG [as TITLE] [--playlist P [at N]]".to_owned()),
                    Err(why) => Err(why),
                }
            }
            "theme" => match words {
                [song, theme @ ..] if !theme.is_empty() => self.song_theme(song, &theme.join(" ")),
                _ => Err("song theme SONG THEME|main".to_owned()),
            },
            "transition" => match words {
                [song, kind @ ..] if !kind.is_empty() => self.song_transition(song, kind),
                _ => Err("song transition SONG KIND [SECONDS] | none".to_owned()),
            },
            "loop" => self.song_loop(words),
            "words" => self.song_words(words),
            "info" => match words {
                [song, settings @ ..] => self.song_info(song, settings),
                [] => Err("song info SONG [artist=… author=… publisher=… year=… ccli=…]".to_owned()),
            },
            _ => return None,
        };
        Some(result)
    }

    fn song_rename(&mut self, song: &str, title: &str) -> Result<Reply, String> {
        let at = self.find_song(song)?;
        let title = title.trim().to_owned();
        if title.is_empty() {
            return Err("song rename SONG to TITLE".to_owned());
        }
        let was = self.show.presentations()[at].title.clone();
        let same = self.listed_songs().iter().any(|(other, have)| *other != at && have.eq_ignore_ascii_case(&title));
        self.with_state(|state| state.pending_title = Some((at, title.clone())));
        self.handle_songs();
        self.save_unsaved();
        let mut text = format!("Renamed {was} to {title}.");
        if same {
            text.push_str(&format!(
                " Another song is called {title} too; give its number (sp songs) to tell them apart."
            ));
        }
        Ok(Reply::done(text))
    }

    /// `song duplicate SONG [as TITLE] [--playlist P [at N]]`: a copy of the song, and with a
    /// playlist, in it too: at N, else just after the song's item there, as Duplicate on that item
    /// puts it (with the item's theme version), else at its end.
    fn song_duplicate(
        &mut self,
        song: &str,
        title: Option<&str>,
        playlist: Option<&str>,
        place: Option<usize>,
    ) -> Result<Reply, String> {
        let at = self.find_song(song)?;
        let spot = playlist.map(|typed| self.duplicate_spot(at, typed, place)).transpose()?;
        let was = self.show.presentations()[at].title.clone();
        let before = self.show.presentations().len();
        self.with_state(|state| state.song_request = Some((at, crate::home::SongRequest::Duplicate { item: None })));
        self.handle_song_request();
        let copy = (before < self.show.presentations().len()).then_some(self.show.presentations().len() - 1);
        let copy = copy.ok_or_else(|| format!("{was} could not be copied."))?;
        if let Some(title) = title.map(str::trim).filter(|t| !t.is_empty()) {
            self.with_state(|state| state.pending_title = Some((copy, title.to_owned())));
            self.handle_songs();
            self.save_unsaved();
        }
        let named = self.show.presentations()[copy].title.clone();
        let Some((list, place, show_with)) = spot else { return Ok(Reply::done(format!("Copied {was} as {named}."))) };
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let key = state.song_keys.get(copy).cloned().ok_or("The copy is gone.")?;
        let item = crate::service::Item::Song { key, title: named.clone(), show_with };
        put_without_opening(state, list, place - 1, item);
        let name = state.services.list[list].name.clone();
        Ok(Reply::done(format!("Copied {was} as {named}, and put it at place {place} in {name}.")))
    }

    /// Where `song duplicate … --playlist P [at N]` puts the copy of the song at `song`: the
    /// playlist's place among the playlists, the place in it (1 first), and the theme version the
    /// item copied from shows in. Asked before the copy is made, so a place that isn't there
    /// makes nothing.
    fn duplicate_spot(
        &self,
        song: usize,
        typed: &str,
        place: Option<usize>,
    ) -> Result<(usize, usize, Option<crate::service::ShowWith>), String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let names: Vec<String> = state.services.list.iter().map(|playlist| playlist.name.clone()).collect();
        let list = find("playlist", &names, typed)?;
        let items = &state.services.list[list].items;
        let count = items.len();
        if let Some(place) = place {
            if !(1..=count + 1).contains(&place) {
                return Err(format!("{} has {count} items; the copy can go at 1 to {}.", names[list], count + 1));
            }
            return Ok((list, place, None));
        }
        let key = state.song_keys.get(song);
        let from = items
            .iter()
            .position(|item| matches!(item, crate::service::Item::Song { key: have, .. } if Some(have) == key));
        Ok(match from {
            Some(from) => (list, from + 2, items[from].show_with()),
            None => (list, count + 1, None),
        })
    }

    fn song_theme(&mut self, song: &str, theme: &str) -> Result<Reply, String> {
        let at = self.find_song(song)?;
        let (id, said) = if theme.eq_ignore_ascii_case("main") || theme.eq_ignore_ascii_case("none") {
            (None, "the main theme".to_owned())
        } else {
            let names: Vec<String> = self.themes.iter().map(|t| t.name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = self.themes.iter().map(|t| t.id).collect();
            let index = find_by_id("theme", &names, &ids, theme)?;
            (Some(self.themes[index].id), format!("the theme {}", names[index]))
        };
        let title = self.show.presentations()[at].title.clone();
        self.with_state(|state| state.song_theme_request = Some((at, id)));
        self.handle_song_theme();
        Ok(Reply::done(format!("{title} now uses {said}.")))
    }

    fn song_transition(&mut self, song: &str, kind: &[String]) -> Result<Reply, String> {
        let at = self.find_song(song)?;
        let under = self.running.as_ref().map(|running| running.home_state.transition);
        let was = self.show.presentations()[at].transition.or(under);
        let transition = parse_transition(kind, was)?;
        let title = self.show.presentations()[at].title.clone();
        self.with_state(|state| state.song_transition_request = Some((at, transition)));
        self.handle_song_transition();
        self.save_unsaved();
        Ok(Reply::done(format!("{title}'s transition: {}.", transition_words(transition.as_ref()))))
    }

    fn song_info(&mut self, song: &str, settings: &[String]) -> Result<Reply, String> {
        let at = self.find_song(song)?;
        let presentation = self.show.presentations()[at].clone();
        if settings.is_empty() {
            let theme = match presentation.theme {
                Some(crate::theme_store::BLANK_THEME_ID) => "Blank",
                Some(id) => self.themes.iter().find(|t| t.id == id).map_or("the main theme", |t| t.name.as_str()),
                None => "the main theme",
            };
            let c = &presentation.copyright;
            let lines = [
                presentation.title.clone(),
                format!("  slides: {}   groups: {}", presentation.slide_count(), presentation.groups.len()),
                format!("  theme: {theme}   transition: {}", transition_words(presentation.transition.as_ref())),
                format!("  artist: {}", c.artist),
                format!("  author: {}", c.author),
                format!("  publisher: {}", c.publisher),
                format!("  year: {}", c.year),
                format!("  ccli: {}", c.ccli_song),
                format!("  loops to the first slide: {}", if presentation.loops { "yes" } else { "no" }),
            ];
            let data = serde_json::json!({
                "title": presentation.title, "id": presentation.id, "rev": crate::control::revs::song_rev(&presentation),
                "slides": presentation.slide_count(),
                "theme": theme, "transition": presentation.transition, "loops": presentation.loops,
                "artist": c.artist, "author": c.author, "publisher": c.publisher, "year": c.year, "ccli": c.ccli_song,
            });
            return Ok(Reply::with(lines.join("\n"), data));
        }
        let mut details = presentation.copyright.clone();
        let mut said = Vec::new();
        for setting in settings {
            let (key, value) = setting.split_once('=').ok_or_else(|| format!("{setting} isn't key=value."))?;
            let field = match key.to_lowercase().as_str() {
                "artist" => &mut details.artist,
                "author" | "writer" | "writers" => &mut details.author,
                "publisher" | "copyright" => &mut details.publisher,
                "year" => &mut details.year,
                "ccli" | "ccli_song" => &mut details.ccli_song,
                other => return Err(format!("{other} isn't a song detail: artist, author, publisher, year, ccli.")),
            };
            let value = value.trim();
            match key.to_lowercase().as_str() {
                "year" if !value.is_empty() && !(value.len() == 4 && value.chars().all(|c| c.is_ascii_digit())) => {
                    return Err(format!("A year is four digits, not {value}."));
                }
                "ccli" | "ccli_song" if !value.chars().all(|c| c.is_ascii_digit()) => {
                    return Err(format!("A CCLI song number is digits only, not {value}."));
                }
                _ => {}
            }
            *field = value.to_owned();
            said.push(format!("{key} \u{201c}{value}\u{201d}"));
        }
        self.with_state(|state| state.copyright_request = Some((at, details)));
        self.handle_copyright();
        self.save_unsaved();
        Ok(Reply::done(format!("{}: {}.", presentation.title, said.join(", "))))
    }

    /// `slide add|delete|move|duplicate|group|label|enable|disable|notes|hotkey|go-next|
    /// transition|template|media …`; `None` for a word that isn't one of them.
    pub(crate) fn ctl_slide_change(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "add" => self.slide_add(words),
            // Several slides (`1,3,5`, `2-4`, `#ID`s) at once: one undo step.
            "delete" | "duplicate" if several_slides(words).is_some() => {
                let (song, picks) = several_slides(words)?;
                self.slides_edit(&song, &picks, |song, places| match word.as_str() {
                    "delete" => slides_deleted(song, places),
                    _ => slides_copied(song, places),
                })
            }
            "move" if slides_moving(words).is_some() => {
                let (song, picks, target) = slides_moving(words)?;
                match target {
                    Some(target) => self.slides_edit(&song, &picks, |song, places| slides_moved(song, places, target)),
                    None => Err("slide move SONG N to M   (N: one slide, or several: 1,3,5, 2-4, #ID…)".to_owned()),
                }
            }
            "delete" => self.slide_edit(words, |song, index, _| {
                song.without_slide(index).map(|song| (song, format!("deleted slide {}", index + 1)))
            }),
            "duplicate" => self.slide_edit(words, |song, index, _| {
                let (_, slide) = song.slide(index)?;
                let copy = slide.clone();
                song.with_slides_after(index, &[copy])
                    .map(|song| (song, format!("copied slide {} after it", index + 1)))
            }),
            "move" => match words {
                [song, number, to, place] if to.eq_ignore_ascii_case("to") => {
                    let count = self.find_song_as_is(song).map(|at| self.show.presentations()[at].slide_count());
                    match (count, place.parse::<usize>()) {
                        (Ok(count), Ok(target)) if !(1..=count).contains(&target) => {
                            Err(format!("{song} has {count} slides; there is no place {target}."))
                        }
                        (_, Err(_)) => Err("slide move SONG N to M".to_owned()),
                        (_, Ok(target)) => {
                            self.slide_edit(&[song.clone(), number.clone()], move |song, index, _| {
                                let to = target - 1;
                                if to == index {
                                    return Some((song.clone(), format!("slide {} is there already", index + 1)));
                                }
                                let (moved, _) = song.with_slides_moved(&[index], to, to > index)?;
                                // It takes the group of the place it lands in.
                                let group = moved.slide(to).map(|(group, _)| group.name.clone()).unwrap_or_default();
                                let joined =
                                    if group.is_empty() { String::new() } else { format!("; it is now in {group}") };
                                Some((moved, format!("moved slide {} to {}{joined}", index + 1, to + 1)))
                            })
                        }
                    }
                }
                _ => Err("slide move SONG N to M".to_owned()),
            },
            "group" => self.slide_set(words, "slide group SONG N NAME", |song, index, value| {
                song.with_group_starting(index, value)
                    .map(|song| (song, format!("slide {} starts the group {value}", index + 1)))
            }),
            "label" => self.slide_change_one(words, "slide label SONG N LABEL|none", |slide, value| {
                slide.label = (!value.eq_ignore_ascii_case("none")).then(|| value.to_owned());
                Ok(format!("label {}", slide.label.as_deref().unwrap_or("none")))
            }),
            "notes" => self.slide_change_one(words, "slide notes SONG N TEXT|none", |slide, value| {
                slide.notes = (!value.eq_ignore_ascii_case("none")).then(|| value.replace("\\n", "\n"));
                Ok(if slide.notes.is_some() { "notes set".to_owned() } else { "no notes".to_owned() })
            }),
            "enable" | "disable" => {
                let on = word == "enable";
                self.slide_edit(words, move |song, index, _| {
                    let (_, slide) = song.slide(index)?;
                    let mut changed = slide.clone();
                    changed.enabled = on;
                    song.with_slide(index, changed).map(|song| {
                        (song, format!("slide {} {}", index + 1, if on { "on (shown)" } else { "off (passed over)" }))
                    })
                })
            }
            "checked" => self.slide_edit(words, |song, index, _| {
                let (_, slide) = song.slide(index)?;
                let said = match slide.check {
                    Some(_) => format!("slide {} marked as checked", index + 1),
                    None => format!("slide {} had nothing to check", index + 1),
                };
                let changed = sp_model::Slide { check: None, ..slide.clone() };
                song.with_slide(index, changed).map(|song| (song, said))
            }),
            "hotkey" => self.slide_change_one(words, "slide hotkey SONG N KEY|none", |slide, value| {
                slide.hot_key = match value {
                    none if none.eq_ignore_ascii_case("none") => None,
                    key if key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) => {
                        key.chars().next().map(|c| c.to_ascii_uppercase())
                    }
                    other => return Err(format!("A hot key is one letter or digit, not {other}.")),
                };
                Ok(format!("hot key {}", slide.hot_key.map_or("none".to_owned(), |c| c.to_string())))
            }),
            // As the slide's menu has it: on to the next slide by itself after so long (and, on
            // the Announcements layer, how long the slide is shown).
            "go-next" => self.slide_change_one(words, "slide go-next SONG N SECONDS|none", |slide, value| {
                slide.advance = match value.parse::<f32>() {
                    _ if value.eq_ignore_ascii_case("none") => None,
                    Ok(seconds) if (1.0..=3600.0).contains(&seconds) => Some(seconds),
                    _ => {
                        return Err(format!(
                            "Go to Next takes a number of seconds from 1 to 3600, or none, not {value}."
                        ));
                    }
                };
                Ok(match slide.advance {
                    Some(seconds) => format!("goes to the next after {seconds} seconds"),
                    None => "doesn't go to the next by itself".to_owned(),
                })
            }),
            "transition" => match words {
                [song, number, kind @ ..] if !kind.is_empty() => {
                    match parse_transition(kind, self.slide_transition_was(song, number)) {
                        Ok(transition) => self.slide_edit(&[song.clone(), number.clone()], move |song, index, _| {
                            let (_, slide) = song.slide(index)?;
                            let mut changed = slide.clone();
                            changed.transition = transition;
                            song.with_slide(index, changed).map(|song| {
                                (
                                    song,
                                    format!(
                                        "slide {}'s transition: {}",
                                        index + 1,
                                        transition_words(transition.as_ref())
                                    ),
                                )
                            })
                        }),
                        Err(problem) => Err(problem),
                    }
                }
                _ => Err("slide transition SONG N KIND [SECONDS] | none".to_owned()),
            },
            "template" => self.slide_template(words),
            "media" => self.slide_media(words),
            "macro" => self.slide_runs(words, true),
            "timer" => self.slide_runs(words, false),
            "web" => self.slide_web(words),
            _ => return None,
        };
        Some(result)
    }

    /// Several slides of a song (`picks`), each found before anything changes (one that isn't
    /// there refuses them all, naming it), changed together by `change` (given the song and the
    /// slides' places, in order) and put in place as one undo step. `change` may find nothing to
    /// do (`None`), and then nothing is put.
    fn slides_edit(
        &mut self,
        song: &str,
        picks: &[crate::commands::ids::Pick],
        change: impl FnOnce(&Presentation, &[usize]) -> Result<SlidesChanged, String>,
    ) -> Result<Reply, String> {
        let at = self.find_song(song)?;
        let presentation = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
        let (names, ids): (Vec<String>, Vec<sp_model::Uuid>) =
            presentation.slides().map(|(group, slide)| (group.name.clone(), slide.id)).unzip();
        let places = crate::commands::ids::resolve("slide", &names, &ids, picks).map_err(|problem| {
            format!("{problem} {} has {} slides; nothing was changed.", presentation.title, ids.len())
        })?;
        let (changed, said, things) = change(&presentation, &places)?;
        if let Some(changed) = changed {
            self.change_song(at, changed);
        }
        let mut reply = Reply::done(format!("{}: {said}.", presentation.title));
        for mut thing in things {
            thing["song"] = serde_json::json!(presentation.title);
            thing["song_id"] = serde_json::json!(presentation.id);
            reply.changed(thing);
        }
        Ok(reply)
    }

    /// Finds the song and slide named by `words[0]` and `words[1]`, makes a changed copy of the
    /// song with `change` (given the song, the slide's index and the rest of the words), and puts
    /// it in place, undoably (so nothing needs --yes; an old one is let by).
    fn slide_edit(
        &mut self,
        words: &[String],
        change: impl FnOnce(&Presentation, usize, &str) -> Option<(Presentation, String)>,
    ) -> Result<Reply, String> {
        let words: Vec<String> = words.iter().filter(|w| *w != "--yes").cloned().collect();
        let [song, number, rest @ ..] = words.as_slice() else {
            return Err("Which song and slide? (SONG N)".to_owned());
        };
        let at = self.find_song(song)?;
        let presentation = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
        let count = presentation.slide_count();
        let index = match crate::slide_cli::slide_by_id(&presentation, number)? {
            Some(index) => index,
            None => {
                number
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=count).contains(n))
                    .ok_or_else(|| crate::control::no_such_slide(&presentation.title, count, number))?
                    - 1
            }
        };
        let (song, said) = change(&presentation, index, &rest.join(" ")).ok_or("That can't be done to that slide.")?;
        self.change_song(at, song);
        Ok(Reply::done(format!("{}: {said}.", presentation.title)))
    }

    /// The same, for a change that needs the rest of the words.
    fn slide_set(
        &mut self,
        words: &[String],
        usage: &str,
        change: impl FnOnce(&Presentation, usize, &str) -> Option<(Presentation, String)>,
    ) -> Result<Reply, String> {
        if words.len() < 3 {
            return Err(usage.to_owned());
        }
        self.slide_edit(words, change)
    }

    /// The same, for a change made to the slide itself, which may refuse the value.
    fn slide_change_one(
        &mut self,
        words: &[String],
        usage: &str,
        change: impl FnOnce(&mut sp_model::Slide, &str) -> Result<String, String>,
    ) -> Result<Reply, String> {
        if words.len() < 3 {
            return Err(usage.to_owned());
        }
        let mut refused = None;
        let reply = self.slide_edit(words, |song, index, value| {
            let (_, slide) = song.slide(index)?;
            let mut changed = slide.clone();
            match change(&mut changed, value) {
                Ok(said) => song.with_slide(index, changed).map(|song| (song, format!("slide {}: {said}", index + 1))),
                Err(problem) => {
                    refused = Some(problem);
                    None
                }
            }
        });
        match refused {
            Some(problem) => Err(problem),
            None => reply,
        }
    }

    /// `slide add SONG [after N] [group NAME] WORDS`.
    fn slide_add(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "slide add SONG [after N] [group NAME] WORDS | --blank | --media ITEM   (\\n starts a new line)";
        let [song, rest @ ..] = words else { return Err(usage.to_owned()) };
        let mut rest: Vec<String> = rest.to_vec();
        let mut after = None;
        let mut group = None;
        // `--blank`: an empty slide laid out like the one before it, as Add Slide makes one;
        // `--media ITEM`: a slide that shows the media bin's item, as Add to … as a Slide does.
        let (mut blank, mut media) = (false, None);
        loop {
            match rest.first().map(|w| w.to_lowercase()).as_deref() {
                Some("after") if rest.len() > 1 => {
                    after = Some(rest[1].parse::<usize>().map_err(|_| usage.to_owned())?);
                    rest.drain(..2);
                }
                Some("group") if rest.len() > 1 => {
                    group = Some(rest[1].clone());
                    rest.drain(..2);
                }
                Some("--blank") if !blank => {
                    blank = true;
                    rest.drain(..1);
                }
                Some("--media") if rest.len() > 1 && media.is_none() => {
                    media = Some(rest[1].clone());
                    rest.drain(..2);
                }
                _ => break,
            }
        }
        let text = rest.join(" ").replace("\\n", "\n");
        let wordless = blank || media.is_some();
        if (blank && media.is_some()) || wordless == !text.trim().is_empty() {
            return Err(usage.to_owned());
        }
        let media = match media {
            Some(typed) => {
                let item = &self.show.media()[crate::control::find_media(self.show.media(), &typed)?];
                Some((crate::home::linked_media_slide(item), item.name.clone()))
            }
            None => None,
        };
        let at = self.find_song(song)?;
        let presentation = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
        let count = presentation.slide_count();
        if let Some(after) = after
            && !(1..=count).contains(&after)
        {
            return Err(crate::control::no_such_slide(&presentation.title, count, &after.to_string()));
        }
        // A new slide at the end, laid out like the one before it, with the words in it; then
        // moved after the slide named, and starting a group if one was named.
        let (mut song, new) = presentation.with_slide_added();
        song = match &media {
            Some((slide, _)) => song.with_slide(new, slide.clone()),
            None if blank => Some(song),
            None => song.with_slide_text(new, &text, ""),
        }
        .ok_or("The slide could not be made.")?;
        let mut place = new;
        if let Some(after) = after
            && after < count
        {
            let (moved, _) = song.with_slides_moved(&[new], after - 1, true).ok_or("The slide could not be moved.")?;
            song = moved;
            place = after;
        }
        if let Some(group) = &group {
            // Only the new slide goes into the group: a slide after it that was in the same group
            // stays in that group (which then goes on after the new one).
            let was = song.slide(place).map(|(g, _)| g.name.clone()).unwrap_or_default();
            let next_was_same = song.slide(place + 1).is_some_and(|(g, _)| g.name == was)
                && song
                    .slide(place)
                    .is_some_and(|(g, _)| g.slides.first().map(|s| s.id) != song.slide(place + 1).map(|(_, s)| s.id));
            song = song.with_group_starting(place, group).ok_or("The group could not be made.")?;
            if next_was_same && !was.is_empty() {
                song = song.with_group_starting(place + 1, &was).ok_or("The group could not be made.")?;
            }
        }
        self.change_song(at, song);
        let shows = media.map_or_else(String::new, |(_, name)| format!(", which shows {name}"));
        Ok(Reply::done(format!("{}: added slide {}{shows}.", presentation.title, place + 1)))
    }

    /// `slide template SONG N NAME|auto`: the song theme's template the slide is drawn with.
    fn slide_template(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "slide template SONG N TEMPLATE|auto";
        let [song, number, name @ ..] = words else { return Err(usage.to_owned()) };
        if name.is_empty() {
            return Err(usage.to_owned());
        }
        let at = self.find_song(song)?;
        let theme = self.theme_of(at).clone();
        let wanted = name.join(" ");
        let template = if wanted.eq_ignore_ascii_case("auto") {
            None
        } else {
            let names: Vec<String> = theme.templates.iter().map(|t| t.name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = theme.templates.iter().map(|t| t.id).collect();
            let at = find_by_id("template", &names, &ids, &wanted)
                .map_err(|problem| format!("{problem} The theme {} has: {}, or auto.", theme.name, names.join(", ")))?;
            Some(theme.templates[at].clone())
        };
        let id = template.as_ref().map(|t| t.id);
        let said =
            template.map_or_else(|| "the template that suits it".to_owned(), |t| format!("the template {}", t.name));
        self.slide_edit(&[song.clone(), number.clone()], move |song, index, _| {
            let (_, slide) = song.slide(index)?;
            let mut changed = slide.clone();
            changed.template = id;
            song.with_slide(index, changed).map(|song| (song, format!("slide {} uses {said}", index + 1)))
        })
    }

    /// `slide media SONG N ITEM|none`: the picture or video from the media bin put behind the
    /// words when the slide goes on screen.
    fn slide_media(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "slide media SONG N MEDIA-ITEM|none";
        let [song, number, name @ ..] = words else { return Err(usage.to_owned()) };
        if name.is_empty() {
            return Err(usage.to_owned());
        }
        let wanted = name.join(" ");
        let item = if wanted.eq_ignore_ascii_case("none") {
            None
        } else {
            let names: Vec<String> = self.show.media().iter().map(|m| m.name.clone()).collect();
            let at = crate::control::find_media(self.show.media(), &wanted)?;
            Some((self.show.media()[at].id, names[at].clone()))
        };
        self.slide_edit(&[song.clone(), number.clone()], move |song, index, _| {
            let (_, slide) = song.slide(index)?;
            let mut changed = slide.clone();
            changed.actions.retain(|action| !matches!(action, ShowAction::Media { .. }));
            if let Some((id, _)) = &item {
                changed.actions.push(ShowAction::Media { id: *id });
            }
            let said =
                item.as_ref().map_or_else(|| "no media".to_owned(), |(_, name)| format!("shows {name} behind it"));
            song.with_slide(index, changed).map(|song| (song, format!("slide {} {said}", index + 1)))
        })
    }

    /// `slide macro SONG N MACRO|none` and `slide timer SONG N TIMER|none`: a macro the slide
    /// runs, or a timer it starts, when it goes on screen, as dropping the macro's or the timer's
    /// card on the slide does; one it has already stays as it is. `none` takes them all off (the
    /// macros, or the timers' Start actions), and `MACRO off` (`TIMER off`) only that one.
    fn slide_runs(&mut self, words: &[String], a_macro: bool) -> Result<Reply, String> {
        let usage = if a_macro {
            "slide macro SONG N MACRO|none   (MACRO off takes one off)"
        } else {
            "slide timer SONG N TIMER|none   (TIMER off takes one off)"
        };
        let [song, number, name @ ..] = words else { return Err(usage.to_owned()) };
        if name.is_empty() {
            return Err(usage.to_owned());
        }
        let (name, off) = match name {
            [name @ .., last] if !name.is_empty() && last.eq_ignore_ascii_case("off") => (name, true),
            name => (name, false),
        };
        let wanted = name.join(" ");
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let one = if wanted.eq_ignore_ascii_case("none") {
            None
        } else if a_macro {
            let names: Vec<String> = state.macros.iter().map(|made| made.name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = state.macros.iter().map(|made| made.id).collect();
            let at = find_by_id("macro", &names, &ids, &wanted)?;
            Some((state.macros[at].id, names[at].clone()))
        } else {
            let names: Vec<String> = state.timers.iter().map(|timer| timer.name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = state.timers.iter().map(|timer| timer.id).collect();
            let at = find_by_id("timer", &names, &ids, &wanted)?;
            Some((state.timers[at].id, names[at].clone()))
        };
        self.slide_edit(&[song.clone(), number.clone()], move |song, index, _| {
            let (_, slide) = song.slide(index)?;
            let mut changed = slide.clone();
            let start = |action: &ShowAction| matches!(action, ShowAction::Timer { act: sp_model::TimerDo::Start, .. });
            let said = match (&one, a_macro, off) {
                (None, true, _) => {
                    changed.macros.clear();
                    "runs no macro".to_owned()
                }
                (None, false, _) => {
                    changed.actions.retain(|action| !start(action));
                    "starts no timer".to_owned()
                }
                (Some((id, name)), true, true) => {
                    changed.macros.retain(|have| have != id);
                    format!("no longer runs the macro {name}")
                }
                (Some((id, name)), false, true) => {
                    changed.set_starts_timer(*id, false);
                    format!("no longer starts the timer {name}")
                }
                (Some((id, name)), true, false) => match changed.add_macro(*id) {
                    true => format!("runs the macro {name} when it goes on screen"),
                    false => format!("runs the macro {name} already"),
                },
                (Some((id, name)), false, false) => match changed.set_starts_timer(*id, true) {
                    true => format!("starts the timer {name} when it goes on screen"),
                    false => format!("starts the timer {name} already"),
                },
            };
            song.with_slide(index, changed).map(|song| (song, format!("slide {} {said}", index + 1)))
        })
    }

    /// `slide web SONG N URL|off`: the address of the slide's web page box (one filling the slide,
    /// behind its words, is made if it has none), or the box taken off.
    fn slide_web(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "slide web SONG N URL|off   (an https:// address)";
        let [song, number, address] = words else { return Err(usage.to_owned()) };
        let off = address.eq_ignore_ascii_case("off") || address.eq_ignore_ascii_case("none");
        let address = if off { String::new() } else { slide_web_address(address) };
        let label = crate::slide_cli::costly_web_label(&address);
        if !off && let Some(refused) = slide_web_refused(&address) {
            return Err(refused);
        }
        self.slide_edit(&[song.clone(), number.clone()], move |song, index, _| {
            let (_, slide) = song.slide(index)?;
            let mut changed = slide.clone();
            let said = if off {
                changed.objects.retain(|object| !matches!(object.kind, ObjectKind::Web { .. }));
                format!("slide {} has no web page", index + 1)
            } else {
                show_web_page(&mut changed, &address);
                match label {
                    Some(label) => format!("slide {} shows {label}", index + 1),
                    None => format!("slide {} shows the web page {address}", index + 1),
                }
            };
            song.with_slide(index, changed).map(|song| (song, said))
        })
    }

    /// `search WORDS`: songs whose title or words have them, as Command-F finds them (folded the
    /// same way: case, ё and е, accents and punctuation make no difference).
    pub(crate) fn ctl_search(&self, typed: &str) -> Result<Reply, String> {
        let wanted = typed.trim().to_lowercase();
        if wanted.is_empty() {
            return Err("search WORDS".to_owned());
        }
        let folded = crate::catalog::fold_for_search(&wanted);
        let holds = |text: &str| {
            if folded.is_empty() {
                text.to_lowercase().contains(&wanted)
            } else {
                crate::catalog::fold_for_search(text).contains(&folded)
            }
        };
        // A number typed finds the songs of that number first, as the find box does: of the
        // same number, the library in front's first.
        let by_number = crate::home::NumberTyped::new(&wanted);
        let state = self.running.as_ref().map(|running| &running.home_state);
        let front: std::collections::HashSet<&str> = state
            .and_then(|state| state.library_shown.and_then(|id| state.libraries.iter().find(|have| have.id == id)))
            .map(|library| library.songs.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let in_front =
            |at: usize| state.and_then(|state| state.song_keys.get(at)).is_some_and(|key| front.contains(key.as_str()));
        let mut found = Vec::new();
        for (number, (at, title)) in self.listed_songs().into_iter().enumerate() {
            let Some(song) = self.show.presentations().get(at) else { continue };
            let its_number = by_number.as_ref().is_some_and(|typed| typed.place(&title, false).is_some());
            let in_title = its_number || holds(&title);
            let slides: Vec<usize> = song
                .slides()
                .enumerate()
                .filter(|(_, (_, slide))| {
                    slide.objects.iter().any(|object| match &object.kind {
                        ObjectKind::Text { text, .. } => holds(text),
                        _ => false,
                    })
                })
                .map(|(index, _)| index + 1)
                .collect();
            if !in_title && slides.is_empty() {
                continue;
            }
            found.push((at, title, number + 1, song.id, in_title, slides));
        }
        if let Some(typed) = &by_number {
            crate::home::NumberTyped::order(&mut found, |(at, title, ..)| typed.place(title, in_front(*at)));
        }
        let mut lines = Vec::new();
        let mut data = Vec::new();
        // Each song keeps its number in `sp songs`, whatever its place here.
        for (_, title, number, id, in_title, slides) in found {
            let where_ = match slides.as_slice() {
                [] => "the title".to_owned(),
                [one] => format!("slide {one}"),
                many => format!("slides {}", many.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")),
            };
            lines.push(format!("{} ({where_})", title));
            data.push(serde_json::json!({
                "song": title, "number": number, "id": id, "title": in_title, "slides": slides,
            }));
        }
        if lines.is_empty() {
            return Err(format!("No song has \u{201c}{}\u{201d} in its title or words.", typed.trim()));
        }
        Ok(Reply::with(numbered(&lines), serde_json::json!(data)))
    }
}

/// The address typed in `sp slide web`, with its scheme filled in when omitted.
pub(crate) fn slide_web_address(address: &str) -> String {
    let address = address.trim();
    if address.contains("://") { address.to_owned() } else { format!("https://{address}") }
}

/// What `sp slide web` says of an address no web page box may show, and why; `None` for one it
/// may. A VoxLive live display's address, or one with a name and password in it, is given by
/// its host only.
pub(crate) fn slide_web_refused(address: &str) -> Option<String> {
    if sp_video::web::allowed(address) {
        return None;
    }
    let named = sp_video::web::parts(address).is_some_and(|(_, authority, _)| authority.contains('@'));
    let costly = crate::slide_cli::costly_web_label(address).is_some();
    let shown = if costly || named { crate::web_host(address) } else { address };
    Some(format!("{shown} isn't an address SoftPresenter shows: {}.", sp_video::web::why_refused(address)))
}

/// `sp slide web`'s change: the slide's web page box shows `address`, or a new one, over the
/// whole slide as `Object::web` makes it, goes just under the slide's words (as one added in
/// the Edit view does).
fn show_web_page(slide: &mut sp_model::Slide, address: &str) {
    let shown = slide.objects.iter_mut().find_map(|object| match &mut object.kind {
        ObjectKind::Web { url } => Some(url),
        _ => None,
    });
    match shown {
        Some(url) => address.clone_into(url),
        None => {
            let at = slide.under_the_words();
            slide.objects.insert(at, sp_model::Object::web(address.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refused address says what is wrong with it, a VoxLive one with a user name in it too
    /// (not "must start with https://"), and gives only the host of one that is paid or holds a
    /// name.
    #[test]
    fn sp_slide_web_says_why_an_address_is_refused() {
        let refused = |typed: &str| slide_web_refused(&slide_web_address(typed));
        assert_eq!(
            refused("https://name@voxlive.app/listen/grace/screen/abc2345").as_deref(),
            Some("voxlive.app isn't an address SoftPresenter shows: it may not hold a user name or password.")
        );
        assert_eq!(
            refused("http://voxlive.app/listen/grace/screen/abc2345").as_deref(),
            Some("voxlive.app isn't an address SoftPresenter shows: it must start with https://.")
        );
        assert_eq!(
            refused("https://user:secret@example.com/clock").as_deref(),
            Some("example.com isn't an address SoftPresenter shows: it may not hold a user name or password.")
        );
        assert_eq!(
            refused("http://example.com").as_deref(),
            Some("http://example.com isn't an address SoftPresenter shows: it must start with https://.")
        );
        assert_eq!(refused("voxlive.app/listen/grace/screen/abc2345"), None);
        assert_eq!(refused("example.com/clock"), None);
    }

    /// A new web page box goes just under the words, over a picture behind them; a second
    /// address changes the box that is there.
    #[test]
    fn sp_slide_web_puts_its_box_under_the_words_and_over_a_picture() {
        use sp_model::{Object, Role, Slide};
        let picture = Object::image("behind.png".to_owned(), "Behind".to_owned(), 16, 9);
        let words = Object::text(Role::primary(), "Words".to_owned());
        let (behind, said) = (picture.id, words.id);
        let mut slide = Slide::new(vec![picture, words]);
        show_web_page(&mut slide, "https://example.org/one");
        let ids: Vec<_> = slide.objects.iter().map(|o| o.id).collect();
        assert_eq!(ids.len(), 3);
        assert_eq!((ids[0], ids[2]), (behind, said), "over the picture, under the words");
        let web = &slide.objects[1];
        assert!(matches!(&web.kind, ObjectKind::Web { url } if url == "https://example.org/one"));
        assert_eq!(web.frame, Some(sp_model::WHOLE_SLIDE));
        show_web_page(&mut slide, "https://example.org/two");
        assert_eq!(slide.objects.len(), 3, "the same box");
        assert!(matches!(&slide.objects[1].kind, ObjectKind::Web { url } if url == "https://example.org/two"));
    }

    #[test]
    fn transitions_are_read_by_name_and_seconds() {
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let parse = |words: &[String]| parse_transition(words, None);
        let fade = parse(&words("fade black 1.5")).unwrap().unwrap();
        assert_eq!((fade.kind, fade.seconds), (TransitionKind::FadeBlack, 1.5));
        assert_eq!(parse(&words("Dissolve")).unwrap().unwrap().kind, TransitionKind::Dissolve);
        assert_eq!(parse(&words("cut")).unwrap().unwrap().seconds, 0.0);
        assert_eq!(parse(&words("none")).unwrap(), None);
        assert!(parse(&words("sparkle")).unwrap_err().contains("Dissolve"));
        assert!(parse(&words("push 9")).is_err());
        // A direction, typed three ways, for the kinds that move; else the one it had.
        use sp_model::Direction;
        let push = |typed: &str, was| parse_transition(&words(typed), was).unwrap().unwrap();
        assert_eq!(push("push from-left 0.6", None).direction, Direction::FromLeft);
        assert_eq!(push("push 0.6 from right", None).direction, Direction::FromRight);
        assert_eq!(push("push bottom", None).direction, Direction::FromBottom);
        assert_eq!(push("push 0.6 from_top", None).seconds, 0.6);
        assert_eq!(push("push", None).direction, Direction::default());
        let was = Some(Transition { direction: Direction::FromRight, ..Transition::default() });
        assert_eq!(push("wipe 1", was).direction, Direction::FromRight, "the direction is kept");
        assert_eq!(push("wipe left 1", was).direction, Direction::FromLeft);
        assert!(parse(&words("dissolve from-left")).unwrap_err().contains("doesn't move"));
        assert!(parse(&words("push left right")).unwrap_err().contains("one direction"));
        assert!(parse(&words("none left")).is_err());
        assert_eq!(transition_words(Some(&push("push left 0.6", None))), "Push 0.6s, from left");
        assert_eq!(transition_words(Some(&Transition::default())), "Dissolve 0.4s");
    }

    #[test]
    fn playlist_items_say_their_kind_and_keep_their_old_line() {
        let id = sp_model::Uuid::new_v4();
        let song = Item::song(id.to_string(), "River Song".to_owned());
        let (line, data) = item_entry(2, &song, &Found::Song { id, number: Some(7) });
        assert_eq!(line, "River Song");
        assert_eq!(data["item"], 2);
        assert_eq!(data["kind"], "song");
        assert_eq!(data["text"], "River Song");
        assert_eq!(data["id"], serde_json::json!(id));
        assert_eq!(data["number"], 7);
        assert_eq!(data["missing"], false);

        // A song that has gone keeps the id it was named by.
        let (line, data) = item_entry(3, &song, &Found::Nothing);
        assert_eq!(line, "River Song (missing)");
        assert_eq!((data["missing"].clone(), data["id"].clone()), (serde_json::json!(true), serde_json::json!(id)));
        assert!(data["number"].is_null());
        let by_title = Item::song("title:Old Hymn".to_owned(), "Old Hymn".to_owned());
        assert!(item_entry(1, &by_title, &Found::Nothing).1["id"].is_null(), "a title is not an id");

        let voxlive = Item::song("title:VoxLive".to_owned(), "VoxLive".to_owned());
        let (line, data) = item_entry(1, &voxlive, &Found::VoxLive);
        assert_eq!((line.as_str(), data["kind"].as_str()), ("VoxLive", Some("voxlive")));

        let video = Item::Media { id, name: "Bars.mp4".to_owned() };
        let (line, data) = item_entry(4, &video, &Found::Media { number: 2, video: true });
        assert_eq!(line, "Bars.mp4 (video)");
        assert_eq!((data["kind"].as_str(), data["media_type"].as_str()), (Some("media"), Some("video")));
        assert_eq!(data["number"], 2);
        assert_eq!(item_entry(4, &video, &Found::Nothing).0, "Bars.mp4 (missing picture or video)");
        let picture = Item::Media { id, name: "Blue.png".to_owned() };
        assert_eq!(item_entry(4, &picture, &Found::Media { number: 1, video: false }).0, "Blue.png (picture)");

        let loop_ = Item::MediaPlaylist { id, name: "Announcements".to_owned() };
        assert_eq!(item_entry(5, &loop_, &Found::MediaPlaylist { number: 1 }).0, "Announcements (media playlist)");
        let (line, data) = item_entry(5, &loop_, &Found::Nothing);
        assert_eq!(
            (line.as_str(), data["kind"].as_str()),
            ("Announcements (missing media playlist)", Some("media_playlist"))
        );

        let header = Item::Header { name: "Worship".to_owned() };
        assert_eq!(item_entry(6, &header, &Found::Nothing).0, "— Worship —");
        let place = Item::Placeholder { name: "Sermon slides".to_owned() };
        let (line, data) = item_entry(7, &place, &Found::Nothing);
        assert_eq!((line.as_str(), data["title"].as_str()), ("Sermon slides (placeholder)", Some("Sermon slides")));

        let passage = Item::Passage(crate::service::SavedPassage {
            lookup: "John 3:16-18".to_owned(),
            numbering: None,
            rows: vec![crate::service::SavedRow { bible: "kjv".to_owned(), verse: None, reference: None }],
            show_verse_numbers: false,
            break_on_new_verse: true,
            display_translation: false,
            reference_style: String::new(),
            show_with: None,
        });
        let (line, data) = item_entry(8, &passage, &Found::Nothing);
        assert_eq!((line.as_str(), data["kind"].as_str()), ("John 3:16-18", Some("passage")));
        assert_eq!(data["bibles"], serde_json::json!(["kjv"]));
    }

    #[test]
    fn a_page_has_an_items_words_in_the_windows_language_and_sp_in_english() {
        use crate::i18n::{Language, english_of, with_language};
        let id = sp_model::Uuid::new_v4();
        let picture = Item::Media { id, name: "pic001.png".to_owned() };
        let found = Found::Media { number: 1, video: false };
        let (line, data) = with_language(Language::Spanish, || item_entry(4, &picture, &found));
        assert_eq!((line.as_str(), data["text"].as_str()), ("pic001.png (picture)", Some("pic001.png (picture)")));
        let for_page = with_language(Language::Spanish, || item_text(&picture, &found));
        assert_eq!(for_page, "pic001.png (imagen)");
        assert_eq!(english_of(&for_page), "pic001.png (picture)");
        let place = Item::Placeholder { name: "Sermón".to_owned() };
        assert_eq!(with_language(Language::Spanish, || item_text(&place, &Found::Nothing)), "Sermón (hueco)");
        let song = Item::song("title:Gone".to_owned(), "Gone".to_owned());
        assert_eq!(with_language(Language::Spanish, || item_text(&song, &Found::Nothing)), "Gone (falta)");
        // Names, headers, passages and songs found are the same in every language.
        let header = Item::Header { name: "Adoración".to_owned() };
        assert_eq!(with_language(Language::Spanish, || item_text(&header, &Found::Nothing)), "— Adoración —");
        assert_eq!(with_language(Language::English, || item_text(&picture, &found)), "pic001.png (picture)");
    }

    #[test]
    fn words_split_at_the_last_keyword() {
        let words: Vec<String> = ["River", "Song", "to", "Sunday", "Morning"].iter().map(|w| w.to_string()).collect();
        let (head, tail) = split_at_word(&words, "to");
        assert_eq!((head.join(" "), tail.as_deref()), ("River Song".to_owned(), Some("Sunday Morning")));
        assert_eq!(split_at_word(&words, "from").1, None);
    }
}
