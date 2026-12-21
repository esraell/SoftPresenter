//! Command-line commands for preparing a service: playlists, libraries, songs and slides, and
//! searching the library. Each does what the window's own control does, through the same
//! requests (so a song change can be undone and is saved), and says what changed.

use sp_model::{ObjectKind, Presentation, Transition, TransitionKind};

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
pub(crate) type SlidesChanged = (Option<Presentation>, String, Vec<serde_json::Value>);

/// `SONG 1,3,5`, `SONG 2-4`, `SONG #ID #ID`: the song and the slides, when the words after the
/// song name several; `None` for one slide, which is found as it always was.
pub(crate) fn several_slides(words: &[String]) -> Option<(String, Vec<crate::commands::ids::Pick>)> {
    let [song, rest @ ..] = words else { return None };
    let rest: Vec<String> = rest.iter().filter(|word| *word != "--yes").cloned().collect();
    let picks = crate::commands::ids::picks(&rest).filter(|picks| crate::commands::ids::names_several(picks))?;
    Some((song.clone(), picks))
}

/// `slide move SONG 1,3,5 to M`: the song, the slides and the place (`None` when what follows
/// "to" is no number), when several slides are named; `None` for one.
pub(crate) fn slides_moving(words: &[String]) -> Option<(String, Vec<crate::commands::ids::Pick>, Option<usize>)> {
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
pub(crate) fn slides_deleted(song: &Presentation, places: &[usize]) -> Result<SlidesChanged, String> {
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
pub(crate) fn slides_copied(song: &Presentation, places: &[usize]) -> Result<SlidesChanged, String> {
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
pub(crate) fn slides_moved(song: &Presentation, places: &[usize], target: usize) -> Result<SlidesChanged, String> {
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
pub(crate) fn split_at_word<'a>(words: &'a [String], keyword: &str) -> (&'a [String], Option<String>) {
    match words.iter().rposition(|w| w.eq_ignore_ascii_case(keyword)) {
        Some(at) if at + 1 < words.len() => (&words[..at], Some(words[at + 1..].join(" "))),
        _ => (words, None),
    }
}

/// The destination in a chooser section, from a one-based place or up/down.
pub(crate) fn chooser_destination(from: usize, count: usize, typed: &str) -> Result<usize, String> {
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

/// `NAME [at N] [in PLAYLIST]`, as `playlist header|media|media-playlist|placeholder|passage`
/// read it: the name's words, the place and the playlist. "in" names a playlist only when one is
/// called that (`names_playlist`), and "at" a place only when a number follows, so either can be
/// part of the name ("Live at Church.mp4").
pub(crate) fn put_words(
    words: &[String],
    names_playlist: impl Fn(&str) -> bool,
) -> (&[String], Option<usize>, Option<String>) {
    let (mut head, mut list) = split_at_word(words, "in");
    if list.as_deref().is_some_and(|typed| !names_playlist(typed)) {
        (head, list) = (words, None);
    }
    let (text, at) = match split_at_word(head, "at") {
        (text, Some(at)) if at.parse::<usize>().is_ok() => (text, at.parse::<usize>().ok()),
        _ => (head, None),
    };
    (text, at, list)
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

    /// `playlist go …` and `playlist passage …`; `None` for any other word. The other changes
    /// after `playlist` are carried out by plan and apply (`commands::playlists`), which
    /// `control()` hands every one of them to before it reaches here.
    pub(crate) fn ctl_playlist_change(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "go" => self.playlist_go(words),
            // `playlist passage REFERENCE [at N] [in PLAYLIST]`
            "passage" => {
                let (text, at, list) = put_words(words, |typed| self.playlist_at(Some(typed)).is_ok());
                self.playlist_passage(&text.join(" "), at, list.as_deref())
            }
            _ => return None,
        };
        Some(result)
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

    /// `library new|rename|delete|add|remove …`; `None` for a word that isn't one of them.
    /// `song duplicate …` and `song info SONG`; `None` for a word that isn't one of them. (`song
    /// rename|theme|transition|loop|words`, and `song info` with details to set, are carried out
    /// by plan and apply: `commands::songs`.)
    pub(crate) fn ctl_song_change(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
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
            "info" => match words {
                [song] => self.song_info(song),
                _ => Err("song info SONG [artist=… author=… publisher=… year=… ccli=…]".to_owned()),
            },
            _ => return None,
        };
        Some(result)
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

    /// `song info SONG`: its details.
    fn song_info(&mut self, song: &str) -> Result<Reply, String> {
        let at = self.find_song(song)?;
        let presentation = self.show.presentations()[at].clone();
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
        Ok(Reply::with(lines.join("\n"), data))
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
pub(crate) fn show_web_page(slide: &mut sp_model::Slide, address: &str) {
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
