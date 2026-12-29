//! The playlist rows on plan and apply (`commands::perform`): `playlist open|add|new|rename|
//! delete|remove|move|header|media|media-playlist|placeholder|fill`, and `playlist item N
//! show-with`.
//!
//! Each plan reads its words as their handler always did, finds what they name with the same
//! refusals in the same order, and says what would change; it changes nothing. Carrying it out
//! changes only that, through the window's own changes (so it can be undone and is saved), and
//! answers in the words it always did. A plan carried out once what it was found against has
//! moved (the playlists' names or order, the items of its playlist, the song, media or version
//! it names) is refused, never applied to whatever is at its places now.
//!
//! What a plan reads besides the playlists (the songs, the media bin, the versions) it reads
//! through a [`Desk`]: the app, or a test's bench, as no test can start the app's windows.

use serde_json::{Value, json};
use sp_engine::Show;
use sp_model::Uuid;

use super::codes::Code;
use super::ids::find as find_by_id;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::control::{Reply, find};
use crate::home::HomeState;
use crate::i18n::{t, tf, tn};
use crate::service::Item;
use crate::service_cli::{chooser_destination, item_in, put_without_opening, put_words, split_at_word};

/// The playlist rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// What a playlist plan reads and changes besides its words, each found as its own command
/// finds it.
pub(crate) trait Desk {
    /// The playlists and what the window keeps beside them; none before the app is ready.
    fn state(&self) -> Option<&HomeState>;
    fn state_mut(&mut self) -> Option<&mut HomeState>;
    fn show(&self) -> &Show;
    /// A song by its name, number or id, as the app has it (`App::find_song_as_is`).
    fn song(&self, typed: &str) -> Result<usize, String>;
    /// The VoxLive item's place among the presentations.
    fn voxlive_slot(&self) -> usize;
    /// A theme's version by its name, number or id (`App::version_named`).
    fn version(&self, typed: &str) -> Result<sp_model::Version, String>;
    /// Reads a song's file again when it changed outside the app, as finding it by its name
    /// does (`App::find_song`).
    fn read_again(&mut self, song: usize);
}

impl Desk for crate::App {
    fn state(&self) -> Option<&HomeState> {
        self.running.as_ref().map(|running| &running.home_state)
    }

    fn state_mut(&mut self) -> Option<&mut HomeState> {
        self.running.as_mut().map(|running| &mut running.home_state)
    }

    fn show(&self) -> &Show {
        &self.show
    }

    fn song(&self, typed: &str) -> Result<usize, String> {
        self.find_song_as_is(typed)
    }

    fn voxlive_slot(&self) -> usize {
        self.voxlive_slot
    }

    fn version(&self, typed: &str) -> Result<sp_model::Version, String> {
        self.version_named(typed)
    }

    fn read_again(&mut self, song: usize) {
        self.freshen(song, false);
    }
}

/// A playlist row's plan: its change, and what it was found against.
#[derive(Clone, Debug)]
pub struct Planned {
    pub(crate) change: Change,
    against: Against,
    /// How many items its playlist had.
    counted: usize,
}

/// What a playlist row changes, all of it found. `at` is the playlist's place among the
/// playlists and `name` its name; places in a playlist are from 0 unless said.
#[derive(Clone, Debug)]
pub(crate) enum Change {
    /// Bring the playlist to the front of the window.
    Open {
        at: usize,
        name: String,
    },
    /// A new, empty playlist at the end.
    New {
        name: String,
    },
    Rename {
        at: usize,
        name: String,
        to: String,
    },
    Delete {
        at: usize,
        name: String,
    },
    /// Take the items at these places out, as one undo step.
    Remove {
        at: usize,
        name: String,
        places: Vec<usize>,
        titles: Vec<String>,
        uids: Vec<Uuid>,
    },
    /// Move the items at these places together, in their order, the first to place `to` (from 1).
    Move {
        at: usize,
        name: String,
        places: Vec<usize>,
        titles: Vec<String>,
        uids: Vec<Uuid>,
        to: usize,
    },
    /// Move the playlist itself to the place `to` among the playlists.
    MoveList {
        at: usize,
        name: String,
        to: usize,
    },
    /// Put a header, a picture or video, a media playlist or a placeholder at `place` (from 1).
    Put {
        at: usize,
        name: String,
        place: usize,
        item: Item,
        what: Put,
    },
    /// Add a song (`song`, its place among the presentations) at `place` (from 1), or at the
    /// end. `found`: found by its name, so its file is read again first if it changed outside.
    Add {
        at: usize,
        name: String,
        place: Option<usize>,
        song: usize,
        found: bool,
        item: Item,
    },
    /// Fill the placeholder at `slot` (its id `uid`) with a song (`song`, found by its name) or
    /// a media item.
    Fill {
        at: usize,
        name: String,
        slot: usize,
        uid: Uuid,
        placeholder: String,
        song: Option<usize>,
        item: Item,
    },
    /// Show the song or passage at `slot` (its id `uid`) in a version, or in the usual look.
    ShowWith {
        at: usize,
        name: String,
        slot: usize,
        uid: Uuid,
        title: String,
        version: Option<sp_model::Version>,
        keep: bool,
    },
}

/// What `playlist header|media|media-playlist|placeholder` puts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Put {
    Header,
    Picture,
    Video,
    MediaPlaylist,
    Placeholder,
}

impl Put {
    /// As the reply names it.
    fn word(self) -> &'static str {
        match self {
            Put::Header => "header",
            Put::Picture => "picture",
            Put::Video => "video",
            Put::MediaPlaylist => "media playlist",
            Put::Placeholder => "placeholder",
        }
    }
}

/// What a plan was found against: the playlists' names and order (`Services::order_rev`), and
/// for a change to a playlist's items, those items (the playlist's place, `Service::rev` and
/// each item's id, so even two alike swapped are noticed).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Against {
    order: String,
    items: Option<(usize, String, Vec<Uuid>)>,
    /// The song it puts in: its place among the presentations, and its id.
    song: Option<(usize, Option<Uuid>)>,
}

impl Against {
    fn of(show: &Show, state: &HomeState, change: &Change) -> Against {
        let items = change.items_of().map(|at| {
            let list = state.services.list.get(at);
            (at, list.map(|list| list.rev()).unwrap_or_default(), list.map(|list| list.uids()).unwrap_or_default())
        });
        Against {
            order: state.services.order_rev(),
            items,
            song: change.song().map(|at| (at, show.presentations().get(at).map(|song| song.id))),
        }
    }
}

impl Change {
    /// The playlist it changes, by its place; none for a new one.
    fn playlist(&self) -> Option<usize> {
        match self {
            Change::New { .. } => None,
            Change::Open { at, .. }
            | Change::Rename { at, .. }
            | Change::Delete { at, .. }
            | Change::Remove { at, .. }
            | Change::Move { at, .. }
            | Change::MoveList { at, .. }
            | Change::Put { at, .. }
            | Change::Add { at, .. }
            | Change::Fill { at, .. }
            | Change::ShowWith { at, .. } => Some(*at),
        }
    }

    /// The playlist whose items it changes or takes away, by its place: none for opening,
    /// renaming or moving one, for which only its name and place (the order) are checked.
    fn items_of(&self) -> Option<usize> {
        match self {
            Change::New { .. } | Change::Open { .. } | Change::Rename { .. } | Change::MoveList { .. } => None,
            _ => self.playlist(),
        }
    }

    /// The song it puts in, by its place among the presentations.
    fn song(&self) -> Option<usize> {
        match self {
            Change::Add { song, .. } | Change::Fill { song: Some(song), .. } => Some(*song),
            _ => None,
        }
    }

    /// The playlist's name, as the plan found it.
    fn name(&self) -> &str {
        match self {
            Change::New { name }
            | Change::Open { name, .. }
            | Change::Rename { name, .. }
            | Change::Delete { name, .. }
            | Change::Remove { name, .. }
            | Change::Move { name, .. }
            | Change::MoveList { name, .. }
            | Change::Put { name, .. }
            | Change::Add { name, .. }
            | Change::Fill { name, .. }
            | Change::ShowWith { name, .. } => name,
        }
    }
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        let playlist = self.change.name();
        match &self.change {
            Change::Open { .. } => tf(
                "control.plan.playlist.open",
                "Show the playlist {playlist} in the window.",
                &[("playlist", playlist)],
            ),
            Change::New { .. } => {
                tf("control.plan.playlist.new", "Make the playlist {playlist}.", &[("playlist", playlist)])
            }
            Change::Rename { to, .. } => tf(
                "control.plan.playlist.rename",
                "Rename the playlist {playlist} to {name}.",
                &[("playlist", playlist), ("name", to)],
            ),
            Change::Delete { .. } => tf(
                "control.plan.playlist.delete",
                "Delete the playlist {playlist}; its songs stay in the library.",
                &[("playlist", playlist)],
            ),
            Change::Remove { titles, .. } => match titles.as_slice() {
                [one] => tf(
                    "control.plan.playlist.remove_one",
                    "Remove {item} from {playlist}.",
                    &[("item", one), ("playlist", playlist)],
                ),
                many => tn(
                    "control.plan.playlist.remove_many",
                    many.len() as u64,
                    "Remove {n} item from {playlist}: {items}.",
                    "Remove {n} items from {playlist}: {items}.",
                    &[("playlist", playlist), ("items", &many.join(", "))],
                ),
            },
            Change::Move { titles, to, .. } => match titles.as_slice() {
                [one] => tf(
                    "control.plan.playlist.move_one",
                    "Move {item} to place {place} in {playlist}.",
                    &[("item", one), ("place", &to.to_string()), ("playlist", playlist)],
                ),
                many => tn(
                    "control.plan.playlist.move_many",
                    many.len() as u64,
                    "Move {n} item to places {first} to {last} in {playlist}: {items}.",
                    "Move {n} items to places {first} to {last} in {playlist}: {items}.",
                    &[
                        ("first", &to.to_string()),
                        ("last", &(to + many.len() - 1).to_string()),
                        ("playlist", playlist),
                        ("items", &many.join(", ")),
                    ],
                ),
            },
            Change::MoveList { to, .. } => tf(
                "control.plan.playlist.move_list",
                "Move the playlist {playlist} to place {place}.",
                &[("playlist", playlist), ("place", &(to + 1).to_string())],
            ),
            Change::Put { place, item, what, .. } => {
                let args = [("item", item.title()), ("place", &place.to_string()), ("playlist", playlist)];
                match what {
                    Put::Header => tf(
                        "control.plan.playlist.put_header",
                        "Put the header {item} at place {place} in {playlist}.",
                        &args,
                    ),
                    Put::Picture => tf(
                        "control.plan.playlist.put_picture",
                        "Put the picture {item} at place {place} in {playlist}.",
                        &args,
                    ),
                    Put::Video => tf(
                        "control.plan.playlist.put_video",
                        "Put the video {item} at place {place} in {playlist}.",
                        &args,
                    ),
                    Put::MediaPlaylist => tf(
                        "control.plan.playlist.put_media_playlist",
                        "Put the media playlist {item} at place {place} in {playlist}.",
                        &args,
                    ),
                    Put::Placeholder => tf(
                        "control.plan.playlist.put_placeholder",
                        "Put the placeholder {item} at place {place} in {playlist}.",
                        &args,
                    ),
                }
            }
            Change::Add { item, .. } => tf(
                "control.plan.playlist.add",
                "Add {song} to {playlist} at place {place}.",
                &[("song", item.title()), ("playlist", playlist), ("place", &self.added_at().to_string())],
            ),
            Change::Fill { placeholder, item, .. } => tf(
                "control.plan.playlist.fill",
                "Fill the placeholder {placeholder} in {playlist} with {item}.",
                &[("placeholder", placeholder), ("playlist", playlist), ("item", item.title())],
            ),
            Change::ShowWith { title, version, keep, .. } => match version {
                Some(version) if *keep => tf(
                    "control.plan.playlist.show_with_kept",
                    "Show {item} in the {version} version, kept after it until switched back.",
                    &[("item", title), ("version", &version.name)],
                ),
                Some(version) => tf(
                    "control.plan.playlist.show_with",
                    "Show {item} in the {version} version.",
                    &[("item", title), ("version", &version.name)],
                ),
                None => {
                    tf("control.plan.playlist.show_with_usual", "Show {item} in the usual look.", &[("item", title)])
                }
            },
        }
    }

    /// Where `playlist add` puts the song, from 1: the place given, or the end.
    fn added_at(&self) -> usize {
        match &self.change {
            Change::Add { place: Some(place), .. } => *place,
            _ => self.counted + 1,
        }
    }

    /// The same for a program: the playlist it acts on (its name, number and, for a change to
    /// its items, their revision as found), the name or place it moves the playlist to (`to`),
    /// and what it puts in or shows in a version (`item`: its title and place, what it is, the
    /// placeholder it fills, the version). What it would make, change or remove is
    /// [`Planned::changed`].
    pub fn data(&self) -> Value {
        let mut data = json!({
            "playlist": {
                "name": self.change.name(),
                "number": self.change.playlist().map(|at| at + 1),
                "rev": self.against.items.as_ref().map(|(_, rev, _)| rev),
            },
        });
        match &self.change {
            Change::Rename { to, .. } => data["to"] = json!(to),
            Change::MoveList { to, .. } => data["to"] = json!(to + 1),
            Change::Put { place, item, what, .. } => {
                data["item"] = json!({"title": item.title(), "number": place, "what": what.word()});
            }
            Change::Add { item, .. } => data["item"] = json!({"title": item.title(), "number": self.added_at()}),
            Change::Fill { slot, uid, placeholder, item, .. } => {
                data["item"] = json!({
                    "title": item.title(), "number": slot + 1, "fills": {"id": uid, "title": placeholder},
                });
            }
            Change::ShowWith { slot, uid, title, version, keep, .. } => {
                data["item"] = json!({
                    "id": uid, "title": title, "number": slot + 1,
                    "version": version.as_ref().map(|version| &version.name), "keep": keep,
                });
            }
            Change::Open { .. }
            | Change::New { .. }
            | Change::Delete { .. }
            | Change::Remove { .. }
            | Change::Move { .. } => {}
        }
        data
    }

    /// What it would make, change or remove, as the real call's reply names it in
    /// `data.changed`, from the playlists as `services` has them: the items it takes out or moves,
    /// or the song it adds, then each playlist it makes, changes (with the revision it would
    /// have) or removes, found by making the same change to a copy of the playlists
    /// ([`preview`]). A song added has no `id` here: it gets one only once it is in.
    pub fn changed(&self, services: &crate::service::Services) -> Vec<Value> {
        let playlist = self.change.name();
        let mut changed: Vec<Value> = match &self.change {
            Change::Remove { places, titles, uids, .. } => places
                .iter()
                .zip(titles)
                .zip(uids)
                .map(|((place, title), uid)| {
                    json!({"kind": "item", "id": uid, "title": title, "playlist": playlist, "was": place + 1, "removed": true})
                })
                .collect(),
            Change::Move { places, titles, uids, to, .. } => places
                .iter()
                .zip(titles)
                .zip(uids)
                .enumerate()
                .map(|(k, ((place, title), uid))| {
                    json!({"kind": "item", "id": uid, "title": title, "playlist": playlist, "was": place + 1, "number": to + k})
                })
                .collect(),
            Change::Add { item, .. } => vec![json!({
                "kind": "item", "title": item.title(), "playlist": playlist, "number": self.added_at(), "made": true,
            })],
            _ => Vec::new(),
        };
        let after = preview(services, &self.change);
        changed.extend(crate::control::revs::playlists_changed(&services.list, &after.list));
        changed
    }
}

/// The playlists as they would be once `change` is made: a copy of them with the same change
/// made through `Services`' own, as [`carry_out`] makes it (a song added or filled in from its
/// file as it was read; an item put in has an id of the copy's, not the one it will get).
fn preview(services: &crate::service::Services, change: &Change) -> crate::service::Services {
    let mut after = services.clone();
    match change.clone() {
        Change::Open { at, .. } => after.show(at),
        Change::New { name } => {
            after.list.push(crate::service::Service {
                name,
                items: Vec::new(),
                uids: Default::default(),
                origin: None,
            });
        }
        Change::Rename { at, to, .. } => {
            if let Some(list) = after.list.get_mut(at) {
                list.name = to;
            }
        }
        Change::Delete { at, .. } => {
            after.remove_at(at);
        }
        Change::Remove { at, places, .. } => {
            after.remove_items(at, &places);
        }
        Change::Move { at, places, to, .. } => {
            match places.as_slice() {
                [one] => after.move_to(at, *one, to - 1),
                several => after.move_block_to(at, several, to - 1),
            };
        }
        Change::MoveList { at, to, .. } => {
            after.move_playlist(at, to);
        }
        Change::Put { at, place, item, .. } | Change::Add { at, place: Some(place), item, .. } => {
            after.place_in(at, place - 1, item);
        }
        Change::Add { at, place: None, item, .. } => {
            after.add_to(at, item);
        }
        Change::Fill { at, slot, item, .. } => {
            after.fill_in(at, slot, item);
        }
        Change::ShowWith { at, slot, version, keep, .. } => {
            let entry = after.list.get_mut(at).and_then(|list| list.items.get_mut(slot));
            if let Some(set) = entry.and_then(Item::show_with_mut) {
                *set = version.map(|version| crate::service::ShowWith { version: version.id, keep });
            }
        }
    }
    after
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    plan_on(app, parsed)
        .map(|planned| Plan { id: parsed.spec.id, step: Step::Playlist(planned) })
        .map_err(|text| Refusal::of(text, "playlist"))
}

/// The plan of a playlist row's words, with the playlists as `desk` has them.
pub(crate) fn plan_on(desk: &impl Desk, parsed: &Parsed) -> Result<Planned, String> {
    let words = parsed.words.get(2..).unwrap_or_default();
    let change = match parsed.spec.id {
        // By its number only, when the order it was read in is sent with it (`--rev`).
        "playlist.open" => {
            let pinned = crate::control::playlist_order_words(&parsed.typed).1.is_some();
            let names = names(desk);
            let at = crate::control::find_in_order("playlist", &names, &words.join(" "), pinned)?;
            Change::Open { at, name: names[at].clone() }
        }
        "playlist.add" => add(desk, words)?,
        "playlist.new" => new(desk, &words.join(" "))?,
        "playlist.rename" => match split_at_word(words, "to") {
            (old, Some(new)) => rename(desk, &old.join(" "), &new)?,
            _ => return Err("playlist rename OLD to NEW".to_owned()),
        },
        "playlist.delete" => delete(desk, words)?,
        // `playlist remove ITEM|1,3|2-4|#ID… [from PLAYLIST]`: several go together.
        "playlist.remove" => {
            let (item, list) = split_at_word(words, "from");
            remove(desk, item, list.as_deref())?
        }
        // Both shapes of `playlist move`, read as their handler always read them: a place after
        // `to` (before any `in PLAYLIST`) moves items, anything else the playlist itself.
        "playlist.move" | "playlist.move-in-list" => {
            let (head, list) = split_at_word(words, "in");
            match split_at_word(head, "to") {
                (item, Some(to)) => match to.parse::<usize>() {
                    Ok(to) => move_items(desk, item, to, list.as_deref())?,
                    Err(_) => return Err("playlist move ITEM to N [in PLAYLIST]".to_owned()),
                },
                _ => move_list(desk, words)?,
            }
        }
        "playlist.header" => put(desk, "header", words)?,
        "playlist.media" => put(desk, "media", words)?,
        "playlist.media-playlist" => put(desk, "media-playlist", words)?,
        "playlist.placeholder" => put(desk, "placeholder", words)?,
        // `playlist fill PLACEHOLDER with SONG | with media ITEM [in PLAYLIST]`
        "playlist.fill" => {
            let (head, list) = split_at_word(words, "in");
            match split_at_word(head, "with") {
                (place, Some(with)) if !place.is_empty() => fill(desk, &place.join(" "), &with, list.as_deref())?,
                _ => return Err("playlist fill PLACEHOLDER with SONG | with media ITEM [in PLAYLIST]".to_owned()),
            }
        }
        "playlist.item-show-with" => show_with(desk, words)?,
        other => return Err(format!("{other} isn't a playlist command.")),
    };
    let state = ready(desk)?;
    let counted = change.playlist().and_then(|at| state.services.list.get(at)).map_or(0, |list| list.items.len());
    Ok(Planned { against: Against::of(desk.show(), state, &change), counted, change })
}

fn ready(desk: &impl Desk) -> Result<&HomeState, String> {
    desk.state().ok_or_else(|| "The app isn't ready.".to_owned())
}

/// The playlists' names, none before the app is ready.
fn names(desk: &impl Desk) -> Vec<String> {
    desk.state().map(|state| state.services.list.iter().map(|list| list.name.clone()).collect()).unwrap_or_default()
}

/// The playlist a name stands for, or the one in front.
fn playlist_at(desk: &impl Desk, typed: Option<&str>) -> Result<usize, String> {
    let state = ready(desk)?;
    match typed {
        Some(typed) => find("playlist", &names(desk), typed),
        None => Ok(state.services.front_at()),
    }
}

/// `playlist add SONG [at N] [to PLAYLIST]`, or the playlist in front, at its end.
fn add(desk: &impl Desk, words: &[String]) -> Result<Change, String> {
    let names = names(desk);
    let (song_part, list_part) = match words.iter().rposition(|w| w.eq_ignore_ascii_case("to")) {
        Some(at) => (&words[..at], Some(&words[at + 1..])),
        None => (words, None),
    };
    // "at N" (at the end of the song's words or of the playlist's) is a place only when a
    // number follows and the words without it name something: a song called "Live at 5" is
    // still that song.
    let split_place = |part: &[String]| -> Option<(String, usize)> {
        let [head @ .., at, number] = part else { return None };
        if head.is_empty() || !at.eq_ignore_ascii_case("at") {
            return None;
        }
        Some((head.join(" "), number.parse().ok()?))
    };
    let mut place = None;
    let mut song_words = song_part.join(" ");
    if let Some((head, number)) = split_place(song_part)
        && (desk.song(&head).is_ok() || desk.song(&song_words).is_err())
    {
        (song_words, place) = (head, Some(number));
    }
    let mut list_words = list_part.map(|part| part.join(" "));
    if let Some(part) = list_part
        && place.is_none()
        && let Some((head, number)) = split_place(part)
        && find("playlist", &names, &part.join(" ")).is_err()
    {
        (list_words, place) = (Some(head), Some(number));
    }
    // "VoxLive" names the VoxLive item, which isn't among the songs, once it has screens.
    let voxlive = song_words.trim().eq_ignore_ascii_case("voxlive")
        && desk.show().presentations().get(desk.voxlive_slot()).is_some_and(|item| item.slide_count() > 0);
    let (song, found) = match (voxlive, desk.song(&song_words)) {
        (true, _) => (desk.voxlive_slot(), false),
        (false, Ok(song)) => (song, true),
        // Not a song: VoxLive's item, before VoxLive has screens, says how to get them.
        (false, Err(_)) if song_words.trim().eq_ignore_ascii_case("voxlive") => {
            return Err("VoxLive isn't connected yet, or has no screens: echo \"$KEY\" | sp voxlive connect".to_owned());
        }
        (false, Err(problem)) => return Err(problem),
    };
    let list = list_words.map(|typed| find("playlist", &names, &typed)).transpose()?;
    let state = ready(desk)?;
    let item = song_item(desk.show(), state, song, "That song can't go in a playlist.")?;
    let at = list
        .unwrap_or_else(|| state.services.list.iter().position(|p| p.name == state.services.front().name).unwrap_or(0));
    let into = names.get(at).cloned().unwrap_or_default();
    // One the playlist has already goes in again, at the end or the place given (sung again
    // later in the service): the reply says where both are, so a script run twice is noticed.
    let count = state.services.list.get(at).ok_or("No such playlist.")?.items.len();
    if let Some(place) = place
        && !(1..=count + 1).contains(&place)
    {
        return Err(format!("{into} has {count} items; a song can go at 1 to {}.", count + 1));
    }
    Ok(Change::Add { at, name: into, place, song, found, item })
}

/// A song as a playlist item: the key that finds it again, and its title.
fn song_item(show: &Show, state: &HomeState, song: usize, gone: &str) -> Result<Item, String> {
    let key = state.song_keys.get(song).cloned().ok_or(gone)?;
    let title = show.presentations().get(song).map(|found| found.title.clone()).unwrap_or_default();
    Ok(Item::song(key, title))
}

fn new(desk: &impl Desk, name: &str) -> Result<Change, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("playlist new NAME".to_owned());
    }
    let state = ready(desk)?;
    if state.services.list.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
        return Err(format!("There is a playlist called {name} already."));
    }
    Ok(Change::New { name: name.to_owned() })
}

fn rename(desk: &impl Desk, old: &str, new: &str) -> Result<Change, String> {
    let at = playlist_at(desk, Some(old))?;
    let new = new.trim();
    let state = ready(desk)?;
    if new.is_empty() {
        return Err("playlist rename OLD to NEW".to_owned());
    }
    if state.services.list.iter().enumerate().any(|(i, p)| i != at && p.name.eq_ignore_ascii_case(new)) {
        return Err(format!("There is a playlist called {new} already."));
    }
    Ok(Change::Rename { at, name: state.services.list[at].name.clone(), to: new.to_owned() })
}

/// At once, as in the window: `sp undo` puts it back (an old --yes is let by).
fn delete(desk: &impl Desk, words: &[String]) -> Result<Change, String> {
    let name: Vec<String> = words.iter().filter(|w| *w != "--yes").cloned().collect();
    let at = playlist_at(desk, Some(&name.join(" ")))?;
    let state = ready(desk)?;
    let title = state.services.list[at].name.clone();
    // There is always one playlist (`Services::remove_at`).
    if state.services.list.len() <= 1 {
        return Err(format!("{title} is the only playlist; there is always one."));
    }
    Ok(Change::Delete { at, name: title })
}

/// The words by which a command names items of a playlist, the playlist it names (`None`: the one
/// in front), and the playlist's rev sent with an `--aim`.
pub(crate) struct ItemNamed {
    pub item: Vec<String>,
    pub playlist: Option<String>,
    pub rev: Option<String>,
}

/// How a command that acts on an item of a playlist names it, read with the splits its handler
/// makes; `None` for any other row (or a shape its handler refuses).
pub(crate) fn item_named(parsed: &Parsed) -> Option<ItemNamed> {
    let words = parsed.words.get(2..).unwrap_or_default();
    let (item, playlist) = match parsed.spec.id {
        "playlist.remove" => {
            let (item, list) = split_at_word(words, "from");
            (item.to_vec(), list)
        }
        "playlist.move" | "playlist.move-in-list" => {
            let (head, list) = split_at_word(words, "in");
            let (item, to) = split_at_word(head, "to");
            to?;
            (item.to_vec(), list)
        }
        "playlist.fill" => {
            let (head, list) = split_at_word(words, "in");
            (split_at_word(head, "with").0.to_vec(), list)
        }
        "playlist.item-show-with" => {
            let words: Vec<String> = words.iter().filter(|word| *word != "--keep").cloned().collect();
            let (head, list) = crate::versions::split_at(&words, "in");
            (crate::versions::split_at(head, "show-with").0.to_vec(), list.map(|words| words.join(" ")))
        }
        "playlist.go" => {
            let (item, _, list) = crate::show_cli::playlist_go_words(words).ok()?;
            (vec![item], list)
        }
        "go.aim" | "next.aim" | "previous.aim" => {
            let aim = crate::control::aim_words(parsed.words.get(1..)?).ok()?.1?;
            return Some(ItemNamed { item: vec![aim.item], playlist: None, rev: aim.rev });
        }
        _ => return None,
    };
    Some(ItemNamed { item, playlist, rev: None })
}

/// The words that may name a playlist in a command whose words don't read as its row's, for each
/// of its `keys` that takes one: after the key (`in`, `from`, `to`, `--playlist`), to the end or
/// to a place (`at N`); and, for the one named first (`playlist rename 3 to Good Friday`), each run
/// from the start to a `to`, or the whole.
pub(crate) fn named_loosely(parsed: &Parsed, keys: &[&str]) -> Vec<String> {
    let words = parsed.rest();
    let is = |at: usize, word: &str| words[at].eq_ignore_ascii_case(word);
    let runs = |from: usize, until: &str| {
        let ends = (from..words.len()).filter(|at| is(*at, until)).chain([words.len()]);
        ends.map(|to| words[from..to].join(" ")).collect::<Vec<_>>()
    };
    let mut named = Vec::new();
    for key in keys {
        if *key == "playlist" {
            named.extend(runs(0, "to"));
            named.extend(words.first().cloned());
            continue;
        }
        for at in (0..words.len()).filter(|at| is(*at, key)) {
            named.extend(runs(at + 1, "at"));
            if key.starts_with("--") {
                named.extend(words.get(at + 1).cloned());
            }
        }
    }
    named
}

/// Whether the words name any item by its place, as [`items`] and [`item_in`] read them: a number
/// that is no item's own title, or one or a range among several.
pub(crate) fn named_by_place(titles: &[String], item: &[String]) -> bool {
    use super::ids::Pick;
    if crate::control::names_a_place(titles, &item.join(" ")) {
        return true;
    }
    super::ids::picks(item)
        .filter(|picks| super::ids::names_several(picks))
        .is_some_and(|picks| picks.iter().any(|pick| matches!(pick, Pick::Number(_) | Pick::Range(..))))
}

/// The places of the items the words name in a playlist: several (`1,3,5`, `2-4`, `#ID`s),
/// each found before anything changes, so one that isn't there refuses them all; or one, by its
/// number, title or id, as [`item_in`] finds it. In the playlist's order, each once.
fn items(state: &HomeState, list: usize, typed: &[String]) -> Result<Vec<usize>, String> {
    let playlist = &state.services.list[list];
    match super::ids::picks(typed).filter(|picks| super::ids::names_several(picks)) {
        Some(picks) => {
            let titles: Vec<String> = playlist.items.iter().map(|item| item.title().to_owned()).collect();
            super::ids::resolve("item", &titles, &playlist.uids(), &picks).map_err(|problem| {
                format!("{problem} {} has {} items; nothing was changed.", playlist.name, titles.len())
            })
        }
        None => item_in(playlist, &typed.join(" ")).map(|at| vec![at]),
    }
}

/// The titles and ids of the items at these places.
fn titles_and_uids(state: &HomeState, at: usize, places: &[usize]) -> (Vec<String>, Vec<Uuid>) {
    let playlist = &state.services.list[at];
    let uids = playlist.uids();
    places.iter().map(|place| (playlist.items[*place].title().to_owned(), uids[*place])).unzip()
}

fn remove(desk: &impl Desk, item: &[String], list: Option<&str>) -> Result<Change, String> {
    let at = playlist_at(desk, list)?;
    let state = ready(desk)?;
    let places = items(state, at, item)?;
    let (titles, uids) = titles_and_uids(state, at, &places);
    Ok(Change::Remove { at, name: state.services.list[at].name.clone(), places, titles, uids })
}

fn move_items(desk: &impl Desk, item: &[String], to: usize, list: Option<&str>) -> Result<Change, String> {
    let at = playlist_at(desk, list)?;
    let state = ready(desk)?;
    let places = items(state, at, item)?;
    let playlist = &state.services.list[at];
    let count = playlist.items.len();
    // Several move together, in their order: the first to the place given.
    let last = count + 1 - places.len();
    if !(1..=last).contains(&to) {
        return Err(match places.len() {
            1 => format!("{} has {count} items; there is no place {to}.", playlist.name),
            n => format!("{} has {count} items; {n} items moved together go at 1 to {last}.", playlist.name),
        });
    }
    let (titles, uids) = titles_and_uids(state, at, &places);
    Ok(Change::Move { at, name: playlist.name.clone(), places, titles, uids, to })
}

/// `playlist move NAME|NUMBER PLACE|up|down`: the playlist itself, among the playlists.
fn move_list(desk: &impl Desk, words: &[String]) -> Result<Change, String> {
    let Some((place, name)) = words.split_last().filter(|(_, name)| !name.is_empty()) else {
        return Err("playlist move NAME|NUMBER PLACE|up|down".to_owned());
    };
    let at = playlist_at(desk, Some(&name.join(" ")))?;
    let state = ready(desk)?;
    let (name, count) = (state.services.list[at].name.clone(), state.services.list.len());
    let to = chooser_destination(at, count, place)?;
    Ok(Change::MoveList { at, name, to })
}

/// Puts a header, a picture or video from the media bin, a media playlist or a placeholder into
/// a playlist, at a place (or at the end). `kind` is the command's word.
fn put(desk: &impl Desk, kind: &str, words: &[String]) -> Result<Change, String> {
    let (text, at, list) = put_words(words, |typed| playlist_at(desk, Some(typed)).is_ok());
    let text = text.join(" ");
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("playlist {kind} NAME [at N] [in PLAYLIST]"));
    }
    let (item, what) = match kind {
        "media" => {
            let bin = desk.show().media();
            let media = &bin[crate::control::find_media(bin, text)?];
            let what = if crate::media::is_video(&media.path) { Put::Video } else { Put::Picture };
            (Item::Media { id: media.id, name: media.name.clone() }, what)
        }
        "media-playlist" => {
            let state = ready(desk)?;
            let names: Vec<String> = state.media_playlists.iter().map(|playlist| playlist.name.clone()).collect();
            let ids: Vec<Uuid> = state.media_playlists.iter().map(|playlist| playlist.id).collect();
            let playlist = &state.media_playlists[find_by_id("media playlist", &names, &ids, text)?];
            (Item::MediaPlaylist { id: playlist.id, name: playlist.name.clone() }, Put::MediaPlaylist)
        }
        "placeholder" => (Item::Placeholder { name: text.to_owned() }, Put::Placeholder),
        _ => (Item::Header { name: text.to_owned() }, Put::Header),
    };
    let list = playlist_at(desk, list.as_deref())?;
    let playlist = &ready(desk)?.services.list[list];
    let place = at.unwrap_or(playlist.items.len() + 1);
    if !(1..=playlist.items.len() + 1).contains(&place) {
        return Err(format!(
            "{} has {} items; a {} can go at 1 to {}.",
            playlist.name,
            playlist.items.len(),
            what.word(),
            playlist.items.len() + 1
        ));
    }
    Ok(Change::Put { at: list, name: playlist.name.clone(), place, item, what })
}

/// Fills a placeholder with a song, or with a picture or video from the media bin (`media
/// ITEM`), as dropping one on it does.
fn fill(desk: &impl Desk, place: &str, with: &str, list: Option<&str>) -> Result<Change, String> {
    let list = playlist_at(desk, list)?;
    let state = ready(desk)?;
    let uids = state.services.list[list].uids();
    let slot = {
        let items: Vec<String> = state.services.list[list].items.iter().map(|item| item.title().to_owned()).collect();
        find_by_id("placeholder", &items, &uids, place)?
    };
    let (song, item) = match with.trim().strip_prefix("media ") {
        Some(media) => {
            let bin = desk.show().media();
            let media = &bin[crate::control::find_media(bin, media)?];
            (None, Item::Media { id: media.id, name: media.name.clone() })
        }
        None => {
            let song = desk.song(with)?;
            (Some(song), song_item(desk.show(), state, song, "That song is gone.")?)
        }
    };
    let playlist = &state.services.list[list];
    let Some(Item::Placeholder { name: placeholder }) = playlist.items.get(slot).cloned() else {
        let title = playlist.items.get(slot).map(|item| item.title().to_owned()).unwrap_or_default();
        return Err(format!("{title} isn't a placeholder; only a placeholder can be filled."));
    };
    Ok(Change::Fill { at: list, name: playlist.name.clone(), slot, uid: uids[slot], placeholder, song, item })
}

/// `playlist item N show-with NAME|usual [--keep] [in PLAYLIST]`: the version a song or a
/// passage of a playlist is shown in when it goes on screen, kept after it or not.
fn show_with(desk: &impl Desk, words: &[String]) -> Result<Change, String> {
    let usage = "playlist item N show-with NAME|usual [--keep] [in PLAYLIST]";
    let keep = words.iter().any(|w| w == "--keep");
    let words: Vec<String> = words.iter().filter(|w| *w != "--keep").cloned().collect();
    let (head, list) = crate::versions::split_at(&words, "in");
    let (item, wanted) = match crate::versions::split_at(head, "show-with") {
        (item, Some(wanted)) if !item.is_empty() && !wanted.is_empty() => (item.join(" "), wanted.join(" ")),
        _ => return Err(usage.to_owned()),
    };
    let list = playlist_at(desk, list.map(|words| words.join(" ")).as_deref())?;
    let state = ready(desk)?;
    let slot = item_in(&state.services.list[list], &item)?;
    let version = if wanted.eq_ignore_ascii_case("usual") { None } else { Some(desk.version(&wanted)?) };
    let playlist = &state.services.list[list];
    let entry = &playlist.items[slot];
    if !entry.can_show_with() {
        return Err("Only a song or a passage can be shown in a version.".to_owned());
    }
    let (name, title, uid) = (playlist.name.clone(), entry.title().to_owned(), playlist.uids()[slot]);
    Ok(Change::ShowWith { at: list, name, slot, uid, title, version, keep })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Playlist(planned) = plan.step else {
        return Err(Refusal::of(format!("{} isn't a playlist command.", plan.id), "playlist"));
    };
    apply_on(app, planned)
}

/// A plan carried out with the playlists as `desk` has them now: refused, with nothing
/// changed, when what it was found against has moved; else carried out, through the window's
/// own changes. A song found by its name whose file changed outside the app is read again
/// first, as finding it always did, and goes in as its file has it now.
pub(crate) fn apply_on(desk: &mut impl Desk, planned: Planned) -> Outcome {
    let refused = |text: String| Refusal::of(text, "playlist");
    if let Some(moved) = moved(desk, &planned) {
        return Err(moved);
    }
    let mut change = planned.change;
    let read_again = match &change {
        Change::Add { song, found: true, .. } => Some((*song, "That song can't go in a playlist.")),
        Change::Fill { song: Some(song), .. } => Some((*song, "That song is gone.")),
        _ => None,
    };
    if let Some((song, gone)) = read_again {
        desk.read_again(song);
        let read = song_item(desk.show(), ready(desk).map_err(refused)?, song, gone).map_err(refused)?;
        if let Change::Add { item, .. } | Change::Fill { item, .. } = &mut change {
            *item = read;
        }
    }
    let selected = desk.show().selected();
    let state = desk.state_mut().ok_or_else(|| refused("The app isn't ready.".to_owned()))?;
    carry_out(state, change, selected).map_err(refused)
}

/// The refusal of a plan whose playlists, playlist, song, media or version have moved since it
/// was made: `changed`, with `data.moved` naming the part to look at again.
fn moved(desk: &impl Desk, planned: &Planned) -> Option<Refusal> {
    let Some(state) = desk.state() else { return Some(Refusal::of("The app isn't ready.".to_owned(), "playlist")) };
    let now = Against::of(desk.show(), state, &planned.change);
    let was = &planned.against;
    let changed = |part: &str, what: &str| {
        let text = tf(
            "control.plan.moved",
            "{what} changed since this was planned, so nothing was done. Look again, then try once more.",
            &[("what", what)],
        );
        Some((part.to_owned(), text))
    };
    let found = if now.order != was.order {
        let text = t(
            "control.plan.playlists_moved",
            "The playlists changed since this was planned, so nothing was done. Look again, then try once more.",
        );
        Some(("playlists".to_owned(), text.to_owned()))
    } else if now.items != was.items {
        changed("playlist", planned.change.name())
    } else if now.song != was.song {
        let song = match &planned.change {
            Change::Add { item, .. } | Change::Fill { item, .. } => item.title(),
            _ => "",
        };
        changed("song", song)
    } else {
        match &planned.change {
            Change::Put { item: Item::Media { id, name }, .. }
            | Change::Fill { item: Item::Media { id, name }, .. }
                if !desk.show().media().iter().any(|media| media.id == *id) =>
            {
                changed("media", name)
            }
            Change::Put { item: Item::MediaPlaylist { id, name }, .. }
                if !state.media_playlists.iter().any(|playlist| playlist.id == *id) =>
            {
                changed("media", name)
            }
            Change::ShowWith { version: Some(version), .. }
                if desk.version(&version.id.to_string()).map(|now| now.id) != Ok(version.id) =>
            {
                changed("version", &version.name)
            }
            _ => None,
        }
    };
    let (part, text) = found?;
    let mut reply = Reply::refused(Code::Changed, text);
    reply.put("moved", json!([part]));
    Some(Refusal(reply))
}

/// The change made, through the window's own changes, and the reply it always had.
fn carry_out(state: &mut HomeState, change: Change, selected: usize) -> Result<Reply, String> {
    match change {
        Change::Open { at, name } => {
            state.open_playlist(at, selected);
            Ok(Reply::done(format!("Showing the playlist {name}.")))
        }
        Change::New { name } => {
            state.services.list.push(crate::service::Service {
                name: name.clone(),
                items: Vec::new(),
                uids: Default::default(),
                origin: None,
            });
            state.services.changed = true;
            Ok(Reply::done(format!("Made the playlist {name}.")))
        }
        Change::Rename { at, to, .. } => {
            let was = std::mem::replace(&mut state.services.list[at].name, to.clone());
            state.services.changed = true;
            Ok(Reply::done(format!("Renamed the playlist {was} to {to}.")))
        }
        Change::Delete { at, name } => {
            // Deleted where it is: the playlist in front stays in front, unless it is this one.
            if !state.delete_playlist(at) {
                return Err(format!("{name} is the only playlist; there is always one."));
            }
            Ok(Reply::done(format!("Deleted the playlist {name}; its songs stay in the library.")))
        }
        Change::Remove { at, places, .. } => {
            let uids = state.services.list[at].uids();
            // The open item of the playlist in front stays open, unless it is one taken out;
            // `sp undo` puts them all back at once.
            let gone = state.take_out_items(at, &places);
            let name = state.services.list[at].name.clone();
            let titles: Vec<&str> = gone.iter().map(|(_, item)| item.title()).collect();
            let mut reply = Reply::done(match titles.as_slice() {
                [one] => format!("Took {one} out of {name}."),
                many => format!("Took {} items out of {name}: {}.", many.len(), many.join(", ")),
            });
            for (place, item) in &gone {
                reply.changed(json!({
                    "kind": "item", "id": uids.get(*place), "title": item.title(), "playlist": name,
                    "was": place + 1, "removed": true,
                }));
            }
            Ok(reply)
        }
        Change::Move { at, places, to, .. } => {
            let playlist = &state.services.list[at];
            let count = playlist.items.len();
            let name = playlist.name.clone();
            let uids = playlist.uids();
            let titles: Vec<String> = places.iter().map(|place| playlist.items[*place].title().to_owned()).collect();
            // In the playlist in front, the open item stays open wherever it now is, and the
            // item on screen (a song it has twice: the copy) is still known as itself.
            match places.as_slice() {
                [one] => state.move_items_with(|services| services.move_to(at, *one, to - 1)),
                several => state.move_items_with(|services| services.move_block_to(at, several, to - 1)),
            };
            crate::applog::event("playlist", &crate::service::moved_words(&places, to - 1, count));
            let mut reply = Reply::done(match titles.as_slice() {
                [one] => format!("Moved {one} to place {to} in {name}."),
                many => format!(
                    "Moved {} items to places {to} to {} in {name}: {}.",
                    many.len(),
                    to + many.len() - 1,
                    many.join(", ")
                ),
            });
            for (k, (place, title)) in places.iter().zip(&titles).enumerate() {
                reply.changed(json!({
                    "kind": "item", "id": uids.get(*place), "title": title, "playlist": name,
                    "was": place + 1, "number": to + k,
                }));
            }
            Ok(reply)
        }
        Change::MoveList { at, name, to } => {
            state.move_playlist(at, to);
            Ok(Reply::done(format!("Moved the playlist {name} to place {}.", to + 1)))
        }
        Change::Put { at, name, place, item, what } => {
            let title = item.title().to_owned();
            put_without_opening(state, at, place - 1, item);
            Ok(Reply::done(format!("Put the {} {title} at place {place} in {name}.", what.word())))
        }
        Change::Add { at, name, place, item, .. } => {
            let title = item.title().to_owned();
            let went = match place {
                Some(place) => {
                    put_without_opening(state, at, place - 1, item.clone());
                    place - 1
                }
                None => state.services.add_to(at, item.clone()).ok_or("No such playlist.")?,
            };
            let mut reply =
                Reply::done(crate::control::added_words(&title, &name, &state.services.places_of(at, &item)));
            let uid = state.services.list.get(at).and_then(|list| list.uids().get(went).copied());
            reply.changed(json!({
                "kind": "item", "id": uid, "title": title, "playlist": name, "number": went + 1, "made": true,
            }));
            Ok(reply)
        }
        Change::Fill { at, slot, item, .. } => {
            let playlist = &state.services.list[at];
            let Some(Item::Placeholder { name: placeholder }) = playlist.items.get(slot).cloned() else {
                let title = playlist.items.get(slot).map(|item| item.title().to_owned()).unwrap_or_default();
                return Err(format!("{title} isn't a placeholder; only a placeholder can be filled."));
            };
            let name = playlist.name.clone();
            let title = item.title().to_owned();
            // A song it has elsewhere already goes in all the same (sung again), and the one
            // there stays where it is; the reply says where.
            let was = state.services.place_of(at, &item).filter(|was| *was != slot);
            // The open item stays open, in the playlist in front too: only the operator opens
            // another (a drop on a placeholder in the window does).
            state.services.fill_in(at, slot, item);
            let filled = format!("Filled the placeholder {placeholder} in {name} with {title}");
            Ok(Reply::done(match was {
                Some(was) => format!("{filled}; it is at place {} too.", was + 1),
                None => format!("{filled}."),
            }))
        }
        Change::ShowWith { at, slot, version, keep, .. } => {
            let entry = &mut state.services.list[at].items[slot];
            let title = entry.title().to_owned();
            let set = entry.show_with_mut().ok_or("Only a song or a passage can be shown in a version.")?;
            *set = version.as_ref().map(|version| crate::service::ShowWith { version: version.id, keep });
            state.services.changed = true;
            Ok(Reply::done(match version {
                Some(version) if keep => {
                    format!("{title} shows in the {} version, kept after it until switched back.", version.name)
                }
                Some(version) => format!("{title} shows in the {} version.", version.name),
                None => format!("{title} shows in the usual look."),
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::commands::resolve::resolve;

    /// The app's playlists, songs, media and versions, without its windows.
    struct Bench {
        show: Show,
        state: HomeState,
        versions: Vec<sp_model::Version>,
        read_again: Vec<usize>,
    }

    impl Desk for Bench {
        fn state(&self) -> Option<&HomeState> {
            Some(&self.state)
        }

        fn state_mut(&mut self) -> Option<&mut HomeState> {
            Some(&mut self.state)
        }

        fn show(&self) -> &Show {
            &self.show
        }

        fn song(&self, typed: &str) -> Result<usize, String> {
            let titles: Vec<String> = self.show.presentations().iter().map(|song| song.title.clone()).collect();
            find("song", &titles, typed)
        }

        fn voxlive_slot(&self) -> usize {
            usize::MAX
        }

        fn version(&self, typed: &str) -> Result<sp_model::Version, String> {
            let names: Vec<String> = self.versions.iter().map(|version| version.name.clone()).collect();
            let ids: Vec<Uuid> = self.versions.iter().map(|version| version.id).collect();
            find_by_id("version", &names, &ids, typed).map(|at| self.versions[at].clone())
        }

        fn read_again(&mut self, song: usize) {
            self.read_again.push(song);
        }
    }

    fn song_item(bench: &Bench, title: &str) -> Item {
        let at = bench.song(title).expect("a song");
        Item::song(bench.state.song_keys[at].clone(), title.to_owned())
    }

    /// Sunday: Amazing Grace, the header Welcome, How Great, River, the placeholder Sermon;
    /// Friday: empty. Morning is a song in neither; Olive.jpg is in the media bin, and Loop is a
    /// media playlist; the themes have the version Communion.
    fn a_bench() -> Bench {
        let mut bench = Bench {
            show: Show::new(Vec::new()),
            state: HomeState::default(),
            versions: Vec::new(),
            read_again: Vec::new(),
        };
        for title in ["Amazing Grace", "How Great", "River", "Morning"] {
            bench.show.add_presentation(Arc::new(sp_model::parse_song_text(title, "[Verse 1]\nWords for this test")));
            bench.state.song_keys.push(format!("{title}.sppres"));
        }
        bench.show.add_media(sp_model::MediaItem::new("Olive.jpg".into(), "/media/Olive.jpg".into()));
        bench.versions.push(sp_model::Version { id: Uuid::from_u128(7), name: "Communion".to_owned() });
        bench.state.media_playlists.push(crate::media::Playlist::new("Loop".to_owned()));
        let items = vec![
            song_item(&bench, "Amazing Grace"),
            Item::Header { name: "Welcome".to_owned() },
            song_item(&bench, "How Great"),
            song_item(&bench, "River"),
            Item::Placeholder { name: "Sermon".to_owned() },
        ];
        let list = |name: &str, items: Vec<Item>| crate::service::Service {
            name: name.to_owned(),
            items,
            uids: Default::default(),
            origin: None,
        };
        bench.state.services.list = vec![list("Sunday", items), list("Friday", Vec::new())];
        bench.state.services.current = 0;
        bench
    }

    fn parsed(words: &[&str]) -> Parsed {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        resolve(&words).unwrap_or_else(|| panic!("{words:?} is a row"))
    }

    /// Everything a playlist change could touch: the playlists with their items and the items'
    /// ids, which is in front and open, and what undo could put back.
    fn seen(state: &HomeState) -> Value {
        let uids: Vec<Vec<Uuid>> = state.services.list.iter().map(|list| list.uids()).collect();
        json!({
            "services": serde_json::to_value(&state.services).expect("services as data"),
            "uids": uids,
            "current": state.services.current,
            "open": state.playlist_open,
            "removed": state.removed.len(),
        })
    }

    fn titles(state: &HomeState, at: usize) -> Vec<String> {
        state.services.list[at].items.iter().map(|item| item.title().to_owned()).collect()
    }

    /// Each playlist row's plan changes nothing, says what would change, and carrying it out
    /// does that, answering as the command always did.
    #[test]
    fn a_playlist_plan_changes_nothing_and_carrying_it_out_does_what_it_said() {
        #[allow(clippy::type_complexity)]
        let rows: &[(&[&str], &str, &str, fn(&HomeState) -> bool)] = &[
            (
                &["playlist", "open", "Friday"],
                "Show the playlist Friday in the window.",
                "Showing the playlist Friday.",
                |state| state.services.current == 1 && state.playlist_open,
            ),
            (&["playlist", "new", "Easter"], "Make the playlist Easter.", "Made the playlist Easter.", |state| {
                state.services.list.last().is_some_and(|list| list.name == "Easter")
            }),
            (
                &["playlist", "rename", "Friday", "to", "Youth"],
                "Rename the playlist Friday to Youth.",
                "Renamed the playlist Friday to Youth.",
                |state| state.services.list[1].name == "Youth",
            ),
            (
                &["playlist", "delete", "Friday"],
                "Delete the playlist Friday; its songs stay in the library.",
                "Deleted the playlist Friday; its songs stay in the library.",
                |state| state.services.list.len() == 1 && state.removed.len() == 1,
            ),
            (
                &["playlist", "remove", "1,3", "from", "Sunday"],
                "Remove 2 items from Sunday: Amazing Grace, How Great.",
                "Took 2 items out of Sunday: Amazing Grace, How Great.",
                |state| titles(state, 0) == ["Welcome", "River", "Sermon"] && state.removed.len() == 1,
            ),
            (&["playlist", "remove", "River"], "Remove River from Sunday.", "Took River out of Sunday.", |state| {
                titles(state, 0) == ["Amazing Grace", "Welcome", "How Great", "Sermon"]
            }),
            (
                &["playlist", "move", "4", "to", "1"],
                "Move River to place 1 in Sunday.",
                "Moved River to place 1 in Sunday.",
                |state| titles(state, 0)[0] == "River",
            ),
            (
                &["playlist", "move", "3-4", "to", "1", "in", "Sunday"],
                "Move 2 items to places 1 to 2 in Sunday: How Great, River.",
                "Moved 2 items to places 1 to 2 in Sunday: How Great, River.",
                |state| titles(state, 0)[..2] == ["How Great", "River"],
            ),
            (
                &["playlist", "move", "Friday", "up"],
                "Move the playlist Friday to place 1.",
                "Moved the playlist Friday to place 1.",
                |state| state.services.list[0].name == "Friday",
            ),
            (
                &["playlist", "header", "Offering", "at", "2"],
                "Put the header Offering at place 2 in Sunday.",
                "Put the header Offering at place 2 in Sunday.",
                |state| titles(state, 0)[1] == "Offering",
            ),
            (
                &["playlist", "media", "Olive.jpg", "in", "Friday"],
                "Put the picture Olive.jpg at place 1 in Friday.",
                "Put the picture Olive.jpg at place 1 in Friday.",
                |state| titles(state, 1) == ["Olive.jpg"],
            ),
            (
                &["playlist", "placeholder", "Prayer"],
                "Put the placeholder Prayer at place 6 in Sunday.",
                "Put the placeholder Prayer at place 6 in Sunday.",
                |state| titles(state, 0).last().is_some_and(|title| title == "Prayer"),
            ),
            (
                &["playlist", "add", "Morning", "at", "1", "to", "Sunday"],
                "Add Morning to Sunday at place 1.",
                "Added Morning to Sunday.",
                |state| titles(state, 0)[0] == "Morning",
            ),
            (
                &["playlist", "add", "River"],
                "Add River to Sunday at place 6.",
                "Added River to Sunday again: it is items 4 and 6 now.",
                |state| titles(state, 0).len() == 6,
            ),
            (
                &["playlist", "media-playlist", "Loop", "in", "Friday"],
                "Put the media playlist Loop at place 1 in Friday.",
                "Put the media playlist Loop at place 1 in Friday.",
                |state| titles(state, 1) == ["Loop"],
            ),
            (
                &["playlist", "fill", "Sermon", "with", "Morning"],
                "Fill the placeholder Sermon in Sunday with Morning.",
                "Filled the placeholder Sermon in Sunday with Morning.",
                |state| titles(state, 0)[4] == "Morning",
            ),
            (
                &["playlist", "item", "3", "show-with", "Communion", "--keep"],
                "Show How Great in the Communion version, kept after it until switched back.",
                "How Great shows in the Communion version, kept after it until switched back.",
                |state| state.services.list[0].items[2].show_with().is_some_and(|with| with.keep),
            ),
        ];
        let mut ids = std::collections::BTreeSet::new();
        for (words, said, reply, done) in rows {
            let mut bench = a_bench();
            let parsed = parsed(words);
            ids.insert(parsed.spec.id);
            let before = seen(&bench.state);
            let planned = plan_on(&bench, &parsed).unwrap_or_else(|why| panic!("{words:?}: {why}"));
            assert_eq!(seen(&bench.state), before, "{words:?}: the plan changed nothing");
            assert_eq!(planned.words(), *said, "{words:?}");
            let services = bench.state.services.clone();
            let predicted = planned.changed(&services);
            let answer = apply_on(&mut bench, planned).unwrap_or_else(|Refusal(why)| panic!("{words:?}: {why:?}"));
            assert!(answer.ok, "{words:?}");
            assert_eq!(answer.text, *reply, "{words:?}");
            assert!(done(&bench.state), "{words:?}: {:?}", titles(&bench.state, 0));
            // What the plan names is what the real call's reply names: the items the change
            // names, then the playlists `control()` finds changed after it, but for the id of an
            // item put in, which only the real call makes.
            let mut real = answer.data.get("changed").and_then(Value::as_array).cloned().unwrap_or_default();
            real.extend(crate::control::revs::playlists_changed(&services.list, &bench.state.services.list));
            for thing in real.iter_mut().filter(|thing| thing["kind"] == "item" && thing["made"] == true) {
                if let Some(fields) = thing.as_object_mut() {
                    fields.remove("id");
                }
            }
            assert_eq!(predicted, real, "{words:?}");
        }
        let on: std::collections::BTreeSet<&str> = crate::commands::catalog::CATALOG
            .iter()
            .filter(|spec| spec.run.is_some() && spec.area == crate::commands::catalog::Area::Playlists)
            .map(|spec| spec.id)
            .collect();
        assert_eq!(ids, on, "each playlist row on plan and apply is tried here");
    }

    /// A placeholder filled by a command, from a phone say, leaves the operator's open item open:
    /// Next goes on from there. The placeholder itself open stays open, filled.
    #[test]
    fn filling_a_placeholder_never_moves_the_open_item() {
        for open in [1, 4] {
            let mut bench = a_bench();
            bench.state.services.chosen = Some(open);
            let planned = plan_on(&bench, &parsed(&["playlist", "fill", "Sermon", "with", "Morning"])).expect("a plan");
            assert!(apply_on(&mut bench, planned).is_ok_and(|reply| reply.ok));
            assert_eq!(titles(&bench.state, 0)[4], "Morning");
            assert_eq!(bench.state.services.chosen, Some(open));
        }
    }

    /// A refusal is the command's own, found before anything is planned, and leaves all as it
    /// was.
    #[test]
    fn a_refused_plan_is_the_commands_own_refusal_and_changes_nothing() {
        let bench = a_bench();
        let before = seen(&bench.state);
        for (words, refused) in [
            (&["playlist", "remove", "1,9"][..], "nothing was changed"),
            (&["playlist", "new", "sunday"], "There is a playlist called sunday already."),
            (&["playlist", "move", "4", "to", "9"], "Sunday has 5 items; there is no place 9."),
            (&["playlist", "move", "1,2", "to", "5"], "Sunday has 5 items; 2 items moved together go at 1 to 4."),
            (&["playlist", "header", "Welcome", "at", "9"], "Sunday has 5 items; a header can go at 1 to 6."),
            (
                &["playlist", "add", "Morning", "at", "9", "to", "Sunday"],
                "Sunday has 5 items; a song can go at 1 to 6.",
            ),
            (&["playlist", "fill", "Welcome", "with", "Morning"], "Welcome isn't a placeholder"),
            (&["playlist", "item", "2", "show-with", "Communion"], "Only a song or a passage"),
            (&["playlist", "rename", "Friday"], "playlist rename OLD to NEW"),
        ] {
            let why = plan_on(&bench, &parsed(words)).expect_err("refused");
            assert!(why.contains(refused), "{words:?}: {why}");
            assert_eq!(seen(&bench.state), before, "{words:?}");
        }
    }

    /// A plan carried out once what it was found against has moved is refused (`changed`), and
    /// nothing is changed: never the items now at its places.
    #[test]
    fn a_plan_carried_out_after_what_it_names_changed_is_refused() {
        let refused = |bench: &mut Bench, planned: Planned| -> (Value, Value) {
            let before = seen(&bench.state);
            let Err(Refusal(reply)) = apply_on(bench, planned) else { panic!("carried out") };
            assert_eq!(reply.code.as_deref(), Some("changed"), "{}", reply.text);
            assert_eq!(seen(&bench.state), before, "nothing changed");
            (reply.data["moved"].clone(), json!(reply.text))
        };
        // Another item put in first: items 1 and 3 are no longer Amazing Grace and How Great.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["playlist", "remove", "1,3"])).expect("planned");
        bench.state.services.list[0]
            .edit(|items| items.insert(0, (Item::Header { name: "Notices".to_owned() }, Uuid::new_v4())));
        let (moved, text) = refused(&mut bench, planned);
        assert_eq!(moved, json!(["playlist"]));
        assert_eq!(
            text,
            json!("Sunday changed since this was planned, so nothing was done. Look again, then try once more.")
        );
        assert_eq!(titles(&bench.state, 0)[..4], ["Notices", "Amazing Grace", "Welcome", "How Great"]);
        // Two alike swapped: the same items, but not the same ones.
        let mut bench = a_bench();
        let again = song_item(&bench, "River");
        bench.state.services.list[0].edit(|items| items.push((again, Uuid::new_v4())));
        let planned = plan_on(&bench, &parsed(&["playlist", "remove", "4"])).expect("planned");
        bench.state.services.list[0].edit(|items| items.swap(3, 5));
        assert_eq!(refused(&mut bench, planned).0, json!(["playlist"]));
        // The playlists renamed: a plan that names one by its place is refused.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["playlist", "open", "Friday"])).expect("planned");
        bench.state.services.list[1].name = "Youth".to_owned();
        assert_eq!(refused(&mut bench, planned).0, json!(["playlists"]));
        // The song put in is another one now.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["playlist", "add", "Morning"])).expect("planned");
        let other = Arc::new(sp_model::parse_song_text("Morning", "[Verse 1]\nOther words"));
        bench.show = Show::new(bench.show.presentations().iter().take(3).cloned().chain([other]).collect());
        assert_eq!(refused(&mut bench, planned).0, json!(["song"]));
        // The version gone.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["playlist", "item", "1", "show-with", "Communion"])).expect("planned");
        bench.versions.clear();
        assert_eq!(refused(&mut bench, planned).0, json!(["version"]));
        // A song found by its name is read again before it goes in, as finding it always did.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["playlist", "add", "Morning"])).expect("planned");
        apply_on(&mut bench, planned).expect("carried out");
        assert_eq!(bench.read_again, [3]);
    }
}
