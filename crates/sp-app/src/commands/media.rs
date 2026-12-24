//! The media rows on plan and apply (`commands::perform`): the Audio tab's player (pause, stop,
//! volume, mute, seek), its switches, playlists and tracks; the media playlists (made, filled,
//! switched, timed, following a folder, deleted, stopped); the media bin's steps, settings,
//! order and deleting, and its input tiles' names and sound; taking the backdrop off; what the
//! preview block's row asks of a video (play, pause, restart, seek, loop, mute, its end and its
//! points); and every video's level.
//!
//! Each plan reads its words as their handler always did, with the same refusals, and finds just
//! what would change: the Audio tab's library or a media playlist as it would be after, or the
//! request the player or the bin would be given, with the reply that says it. It changes nothing,
//! and opens no file, decoder or sound device: a live row's plan reads only the values it decides
//! from. Carrying it out makes that change through the functions its command always used, and
//! answers in the words it always did. The handlers carry out the same plans for words that are
//! no row (`audio stop now`, `backdrop none`), so both answer alike. A plan carried out once what
//! it was found against has moved (the library, the media playlists, the bin, the track playing,
//! the volume, the video playing) is refused (`changed`), never carried out on what is there now.
//!
//! The media rows not on plan and apply yet, and why, are in `perform`'s table.

use std::path::PathBuf;

use serde_json::{Value, json};
use sp_model::{ImageFit, MediaItem, Uuid};

use super::codes::Code;
use super::ids::find as find_by_id;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::audio::{Library, Playing};
use crate::control::{Reply, find_media, find_media_many};
use crate::home::{AudioRequest, HomeState, MediaRequest, VideoLive, VideoRequest};
use crate::i18n::{t, tf};
use crate::studio::RowVideo;

/// The media rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A media row's plan: the change, what it was found against, and what it does, in words and
/// for a program.
#[derive(Clone, Debug)]
pub struct Planned {
    change: Change,
    against: Against,
    words: String,
    data: Value,
}

impl Planned {
    pub fn words(&self) -> String {
        self.words.clone()
    }

    /// What the question Live lock asks says of it (`mcp::outlook`): the picture or video a step
    /// through the bin would put on, its name quoted; `None` for the rest.
    pub(crate) fn asked(&self, quoted: impl Fn(&str) -> String) -> Option<String> {
        let Change::StepBin { .. } = self.change else { return None };
        let name = self.data["item"]["name"].as_str()?;
        Some(tf("mcp.confirm.media", "Show {item} behind the words.", &[("item", &quoted(name))]))
    }

    /// What it does (`does`), and what it acts on and the values it sets.
    pub fn data(&self) -> Value {
        self.data.clone()
    }

    /// What the real call names in `data.changed`: the items a delete takes out of the bin, with
    /// their places before. Nothing else the media rows change is named there.
    pub fn changed(&self) -> Vec<Value> {
        match &self.change {
            Change::DeleteFromBin { places, items, yes: true, .. } => removed_from_bin(places, items),
            _ => Vec::new(),
        }
    }
}

/// What a media row does, all of it found.
#[derive(Clone, Debug)]
pub(crate) enum Change {
    /// The Audio tab's playlists and switches as they would be, and the reply.
    Library {
        library: Box<Library>,
        said: String,
    },
    NewAudioPlaylist {
        name: String,
    },
    /// An audio playlist deleted, by its place (`undo` puts it back).
    DeleteAudioPlaylist {
        at: usize,
        name: String,
    },
    /// A request to the audio player, and the reply.
    Player {
        request: AudioRequest,
        said: String,
    },
    /// Nothing to change: the reply, with its data.
    Same {
        said: String,
        data: Option<Value>,
    },
    NewMediaPlaylist {
        name: String,
    },
    /// A media playlist as it would be, by its place; `follows` when it is to follow a folder,
    /// which is read as it starts to.
    MediaPlaylist {
        at: usize,
        playlist: Box<crate::media::Playlist>,
        said: String,
        follows: bool,
    },
    /// Deleted only with `--yes`; without it, carrying it out says so.
    DeleteMediaPlaylist {
        at: usize,
        name: String,
        yes: bool,
    },
    StopMediaPlaylist,
    /// The bin's item at `to` behind the words.
    StepBin {
        to: usize,
        said: String,
    },
    /// A bin item's look.
    Look {
        at: usize,
        /// `None` with no `scaling=`: it stays as it is, chosen or not.
        fit: Option<ImageFit>,
        looping: bool,
    },
    /// A bin item moved, to the slot the bin's move takes (`MediaRequest::Move`).
    MoveInBin {
        at: usize,
        slot: usize,
        id: Uuid,
        name: String,
    },
    /// Items taken out of the bin, by their places; only with `--yes`.
    DeleteFromBin {
        places: Vec<usize>,
        items: Vec<(Uuid, String)>,
        yes: bool,
        /// Where they are still used, as the question before says it.
        used: Option<String>,
    },
    /// An input tile named, as typed (empty: its input's own name again).
    RenameTile {
        id: Uuid,
        was: String,
        name: String,
    },
    /// A request for an input tile, and the reply.
    Tile {
        request: MediaRequest,
        said: String,
        data: Value,
    },
    ClearBackdrop,
    VideoLevel(u8),
    /// A request to a layer's video, as the preview block's row's keys ask it, and the reply (an
    /// end action's is found once it is kept: what the video will do then).
    Video {
        layer: RowVideo,
        request: VideoRequest,
        said: String,
    },
    /// The sound of the input tile behind the words, which `video mute` mutes when no video is
    /// there.
    NdiMute {
        id: Uuid,
        muted: bool,
    },
}

/// What a plan was found against.
#[derive(Clone, Debug, PartialEq)]
enum Against {
    /// Nothing: it does the same whatever is there.
    Nothing,
    /// The Audio tab's playlists and switches.
    Library(Box<Library>),
    /// The track the player has, and whether it is paused: the player's own state, or the
    /// tab's copy of it (`audio_playing`), as the row reads it.
    Player(Option<Uuid>, bool),
    Playing(Option<Uuid>),
    /// The volume, and the one a mute comes back to.
    Volume(f32, Option<f32>),
    MediaPlaylists(Vec<crate::media::Playlist>),
    /// The media bin.
    Bin(Vec<MediaItem>),
    /// The bin's items by their ids, and the one behind the words.
    Shown(Vec<Uuid>, Option<usize>),
    /// A layer's video, by its bin item. Never where it is or whether it is playing: its decoder
    /// changes both by itself (it may end between plan and apply), and `video play` and `pause`
    /// look again as they are carried out ([`playing_already`]).
    Video(RowVideo, Option<Uuid>),
}

impl Against {
    /// The same thing as it is now.
    fn now(&self, seen: &Seen) -> Against {
        let state = seen.state;
        match self {
            Against::Nothing => Against::Nothing,
            Against::Library(_) => {
                state.map_or(Against::Nothing, |state| Against::Library(Box::new(state.audio.clone())))
            }
            Against::Player(..) => Against::Player(seen.playing.track, seen.playing.paused),
            Against::Playing(_) => Against::Playing(state.and_then(|state| state.audio_playing.track)),
            Against::Volume(..) => {
                state.map_or(Against::Nothing, |state| Against::Volume(state.audio_volume, state.audio_muted_from))
            }
            Against::MediaPlaylists(_) => {
                state.map_or(Against::Nothing, |state| Against::MediaPlaylists(state.media_playlists.clone()))
            }
            Against::Bin(_) => Against::Bin(seen.bin.to_vec()),
            Against::Shown(..) => Against::Shown(seen.bin.iter().map(|item| item.id).collect(), seen.asked_last()),
            Against::Video(layer, _) => Against::Video(*layer, seen.videos.on(*layer).id),
        }
    }

    /// Its refusal when it has moved since (`changed`), naming what moved (`data.moved`).
    fn moved(&self, seen: &Seen) -> Option<Refusal> {
        if self.now(seen) == *self {
            return None;
        }
        let (part, what) = match self {
            Against::Nothing => return None,
            Against::Library(_) => ("audio", t("control.plan.media.moved_audio", "The Audio tab")),
            Against::Player(..) | Against::Playing(_) => {
                ("track", t("control.plan.media.moved_track", "The track playing"))
            }
            Against::Volume(..) => ("volume", t("control.plan.media.moved_volume", "The audio's volume")),
            Against::MediaPlaylists(_) => {
                ("media_playlists", t("control.plan.media.moved_playlists", "The media playlists"))
            }
            Against::Bin(_) | Against::Shown(..) => ("media", t("control.plan.media.moved_bin", "The media bin")),
            Against::Video(..) => ("video", t("control.plan.media.moved_video", "The video playing")),
        };
        let text = tf(
            "control.plan.moved",
            "{what} changed since this was planned, so nothing was done. Look again, then try once more.",
            &[("what", what)],
        );
        let mut reply = Reply::refused(Code::Changed, text);
        reply.put("moved", json!([part]));
        Some(Refusal(reply))
    }
}

/// What a media plan reads: the window's state, the media bin and what it shows, the audio
/// player's own state, and whether the command may open a folder on the computer.
pub(crate) struct Seen<'a> {
    state: Option<&'a HomeState>,
    /// The songs, and the themes, for where an item is used before it is deleted.
    show: Option<&'a sp_engine::Show>,
    themes: &'a [sp_model::Theme],
    bin: &'a [MediaItem],
    live: Option<usize>,
    /// The picture asked for that is still being read (`HomeState::asked_picture`).
    waited: Option<usize>,
    /// The player's own state (`Player::playing`), not the tab's copy, which is brought up to
    /// date only each tick: a second `audio pause on` sent at once is told "already".
    playing: Playing,
    /// Refused while a remote page's or an assistant's command runs (`App::only_at_the_computer`).
    here: Result<(), String>,
    videos: Videos<'a>,
}

/// Whether a video is playing, where it is and how long it is, in seconds.
type PlayerSeen = (bool, f64, Option<f64>);

/// A layer's video as `sp video` reads it (`App::layer_video`): what the window shows of it, and
/// its player's state, read from the player at once.
#[derive(Clone, Copy, Default)]
pub(crate) struct LayerVideo<'a> {
    /// Its bin item (on the Announcements layer, the item announced), while it has a player.
    id: Option<Uuid>,
    live: Option<&'a VideoLive>,
    /// `None` with no player.
    player: Option<PlayerSeen>,
}

/// The video on each layer, the layer whose video the row's SOUND key mutes, and the input tile
/// behind the words.
#[derive(Clone, Copy, Default)]
pub(crate) struct Videos<'a> {
    media: LayerVideo<'a>,
    announced: LayerVideo<'a>,
    /// The layer of the video the preview block's row has the keys of (`studio::row_video`).
    row: Option<RowVideo>,
    ndi: Option<Uuid>,
}

impl<'a> Videos<'a> {
    fn of(app: &'a crate::App) -> Videos<'a> {
        let layer = |layer: RowVideo, id: Option<Uuid>| {
            let (live, player) = app.layer_video(layer);
            let player = player.map(|player| (player.playing(), player.position(), player.duration()));
            LayerVideo { id: id.filter(|_| player.is_some()), live, player }
        };
        Videos {
            media: layer(RowVideo::Media, app.video.as_ref().map(|(id, _)| *id)),
            announced: layer(RowVideo::Announcement, app.announcing.as_ref().and_then(|on| on.item)),
            row: app
                .running
                .as_ref()
                .and_then(|running| crate::studio::row_video(&running.home_state))
                .map(|(of, _)| of),
            ndi: app.live_ndi_item().map(|item| item.id),
        }
    }

    fn on(&self, layer: RowVideo) -> &LayerVideo<'a> {
        match layer {
            RowVideo::Media => &self.media,
            RowVideo::Announcement => &self.announced,
        }
    }
}

impl<'a> Seen<'a> {
    fn of(app: &'a crate::App) -> Seen<'a> {
        Seen {
            state: app.running.as_ref().map(|running| &running.home_state),
            show: Some(&app.show),
            themes: &app.themes,
            bin: app.show.media(),
            live: app.show.live_media(),
            waited: app.asked_picture_at(),
            playing: app.player.playing(),
            here: app.only_at_the_computer(crate::remote::policy::AtComputer::FollowFolder),
            videos: Videos::of(app),
        }
    }

    /// The picture or video asked for last: one still being read, or else the one that shows.
    fn asked_last(&self) -> Option<usize> {
        self.waited.or(self.live)
    }

    fn ready(&self) -> Result<&'a HomeState, String> {
        self.state.ok_or_else(|| "The app isn't ready.".to_owned())
    }
}

fn planned(change: Change, against: Against, words: String, data: Value) -> Planned {
    Planned { change, against, words, data }
}

/// Nothing changes, as the reply says.
fn same(said: String, data: Option<Value>, against: Against) -> Planned {
    let mut shown = json!({ "does": "nothing" });
    if let (Some(fields), Some(more)) = (shown.as_object_mut(), data.as_ref().and_then(Value::as_object)) {
        fields.extend(more.clone());
    }
    let words = t("control.plan.media.nothing", "Change nothing: it is so already.").to_owned();
    planned(Change::Same { said, data }, against, words, shown)
}

/// A bin item, for a plan's data.
fn item_json(bin: &[MediaItem], at: usize) -> Value {
    bin.get(at).map_or(Value::Null, |item| json!({ "number": at + 1, "name": item.name, "id": item.id }))
}

/// `data.changed` for items taken out of the bin, by their places before.
fn removed_from_bin(places: &[usize], items: &[(Uuid, String)]) -> Vec<Value> {
    places
        .iter()
        .zip(items)
        .map(
            |(place, (id, name))| json!({ "kind": "media", "id": id, "name": name, "was": place + 1, "removed": true }),
        )
        .collect()
}

/// `words … to MORE` split at the last `to`, both sides with words.
fn split_at_to(words: &[String]) -> Option<(String, String)> {
    let at = words.iter().rposition(|w| w.eq_ignore_ascii_case("to"))?;
    let (before, after) = (words[..at].join(" "), words[at + 1..].join(" "));
    (!before.trim().is_empty() && !after.trim().is_empty()).then_some((before, after))
}

/// The plan for a media command's words, read as their handler reads them (`args`, from the
/// command's first word); `None` for words whose handler isn't on plan and apply.
pub(crate) fn plan_words(seen: &Seen, args: &[String]) -> Option<Result<Planned, String>> {
    let lower = |at: usize| args.get(at).map(|word| word.to_lowercase()).unwrap_or_default();
    let (first, second, third) = (lower(0), lower(1), lower(2));
    Some(match (first.as_str(), second.as_str()) {
        ("audio", "pause" | "stop" | "seek" | "mute" | "volume") => player_plan(seen, &second, args),
        ("audio", "shuffle" | "through" | "loop" | "crossfade") => switch_plan(seen, &second, &args[2..]),
        ("audio", "playlist") if matches!(third.as_str(), "new" | "delete" | "use" | "rename") => {
            audio_playlist_plan(seen, &third, &args[3..])
        }
        ("audio", "track") if matches!(third.as_str(), "move" | "rename" | "remove") => {
            track_plan(seen, &third, &args[3..])
        }
        (
            "media-playlist",
            "new" | "add" | "remove" | "off" | "on" | "seconds" | "item-seconds" | "announce" | "follow" | "delete",
        ) => media_playlist_plan(seen, &second, &args[2..]),
        ("media-playlist", "stop") => Ok(planned(
            Change::StopMediaPlaylist,
            Against::Nothing,
            t("control.plan.media.playlist_stop", "Stop the media playlist.").to_owned(),
            json!({ "does": "stop" }),
        )),
        ("media", "next" | "previous" | "prev" | "back") => step_plan(seen, second == "next"),
        ("media", "set") => look_plan(seen, &args[2..]),
        ("media", "move") => move_plan(seen, &args[2..]),
        ("media", "delete") => delete_plan(seen, args),
        ("media", "input") if third == "rename" && args.len() > 3 => rename_tile_plan(seen, &args[3..]),
        ("media", "input") if third == "mute" && args.len() >= 5 => mute_tile_plan(seen, &args[3..]),
        // Too few words for either: their handler's usage line, as for any other `media input`.
        ("media", "input") if matches!(third.as_str(), "rename" | "mute") => {
            Err(crate::control::INPUT_USAGE.to_owned())
        }
        ("backdrop", "clear" | "remove" | "none") => Ok(planned(
            Change::ClearBackdrop,
            Against::Nothing,
            t(
                "control.plan.media.backdrop_clear",
                "Take the backdrop off: the screens are black when nothing is showing.",
            )
            .to_owned(),
            json!({ "does": "clear_backdrop", "backdrop": seen.state.is_some_and(|state| state.backdrop.is_some()) }),
        )),
        ("video", "level") => return level_plan(args),
        ("video", "play" | "pause" | "restart" | "seek" | "loop" | "mute" | "end" | "starts-at" | "ends-at") => {
            video_plan(seen, args)
        }
        _ => return None,
    })
}

/// `audio pause [on|off]`, `stop`, `seek TIME`, `mute on|off` and `volume N`.
fn player_plan(seen: &Seen, word: &str, args: &[String]) -> Result<Planned, String> {
    let state = seen.ready()?;
    Ok(match word {
        // Bare, the window's play/pause button; `on` and `off` say which, as a switch flipped
        // to what it already is changes nothing.
        "pause" if args.len() == 2 => planned(
            Change::Player {
                request: AudioRequest::TogglePause,
                said: "Paused the audio, or played it on if it was paused.".to_owned(),
            },
            Against::Nothing,
            t("control.plan.media.pause_toggle", "Pause the audio, or play it on if it is paused.").to_owned(),
            json!({ "does": "pause_toggle" }),
        ),
        "pause" => {
            let pause = match args.get(2).map(|word| word.to_lowercase()).as_deref() {
                Some("on") if args.len() == 3 => true,
                Some("off") if args.len() == 3 => false,
                _ => return Err("audio pause [on|off]".to_owned()),
            };
            let playing = seen.playing;
            let id = playing.track.ok_or("No track is playing or paused.")?;
            let name = state.audio.track(id).map_or_else(|| "The audio".to_owned(), |track| track.name.clone());
            let data = json!({ "track": name, "paused": playing.paused });
            let against = Against::Player(playing.track, playing.paused);
            match (pause, playing.paused) {
                (true, true) => same(format!("{name} is paused already."), Some(data), against),
                (false, false) => same(format!("{name} is playing already."), Some(data), against),
                (true, false) => planned(
                    Change::Player { request: AudioRequest::TogglePause, said: format!("Paused {name}.") },
                    against,
                    tf("control.plan.media.pause", "Pause {track}.", &[("track", &name)]),
                    json!({ "does": "pause", "track": name }),
                ),
                (false, true) => planned(
                    Change::Player { request: AudioRequest::TogglePause, said: format!("Playing {name} on.") },
                    against,
                    tf("control.plan.media.play_on", "Play {track} on.", &[("track", &name)]),
                    json!({ "does": "play_on", "track": name }),
                ),
            }
        }
        "stop" => planned(
            Change::Player { request: AudioRequest::Stop, said: "Stopped the audio.".to_owned() },
            Against::Nothing,
            t("control.plan.media.stop", "Stop the audio.").to_owned(),
            json!({ "does": "stop" }),
        ),
        "seek" => {
            let playing = state.audio_playing;
            let id = playing.track.ok_or("No track is playing or paused.")?;
            let typed = args.get(2..).map(|words| words.join(" ")).unwrap_or_default();
            if typed.trim().is_empty() {
                return Err("audio seek TIME   (1:23, 83 for seconds, +15 or -15)".to_owned());
            }
            let to = crate::audio::seek_to(&typed, playing.position, playing.length)?;
            let name = state.audio.track(id).map_or_else(String::new, |track| track.name.clone());
            let of = playing.length.map_or_else(String::new, |length| format!(" of {}", crate::audio::clock(length)));
            let at = crate::audio::clock(to);
            planned(
                Change::Player { request: AudioRequest::Seek(to), said: format!("{name}: at {at}{of}.") },
                Against::Playing(playing.track),
                tf("control.plan.media.seek", "Move {track} to {at}.", &[("track", &name), ("at", &at)]),
                json!({ "does": "seek", "track": name, "seconds": to.as_secs_f64() }),
            )
        }
        "mute" => {
            let against = Against::Volume(state.audio_volume, state.audio_muted_from);
            let level = |volume: f32| (volume * 100.0).round();
            let (on, said, already) = match args.get(2).map(String::as_str) {
                Some("on") if state.audio_volume == 0.0 => (true, "The audio is muted already.".to_owned(), true),
                Some("on") => (true, "Muted the audio.".to_owned(), false),
                Some("off") if state.audio_volume > 0.0 => (false, "The audio isn't muted.".to_owned(), true),
                Some("off") => {
                    let back = level(state.audio_muted_from.unwrap_or(1.0));
                    (false, format!("The audio is back, at volume {back}."), false)
                }
                _ => return Err("audio mute on|off".to_owned()),
            };
            let words = match (on, already) {
                (_, true) => t("control.plan.media.nothing", "Change nothing: it is so already.").to_owned(),
                (true, false) => t("control.plan.media.mute", "Mute the audio.").to_owned(),
                (false, false) => tf(
                    "control.plan.media.unmute",
                    "Bring the audio back, at volume {level}.",
                    &[("level", &level(state.audio_muted_from.unwrap_or(1.0)).to_string())],
                ),
            };
            // A mute asked for when it is so already is still given to the player, as always.
            planned(
                Change::Player { request: AudioRequest::Mute(on), said },
                against,
                words,
                json!({ "does": "mute", "on": on, "already": already }),
            )
        }
        _ => {
            let level: f32 = args.get(2).and_then(|w| w.parse().ok()).ok_or("audio volume 0-100")?;
            if !(0.0..=100.0).contains(&level) {
                return Err(format!("The volume goes from 0 to 100, not {level}."));
            }
            planned(
                Change::Player { request: AudioRequest::Volume(level / 100.0), said: format!("Volume {level}.") },
                Against::Nothing,
                tf("control.plan.media.volume", "Set the audio's volume to {level}.", &[("level", &level.to_string())]),
                json!({ "does": "volume", "level": level }),
            )
        }
    })
}

/// `audio shuffle|through|loop on|off` and `audio crossfade SECONDS`.
fn switch_plan(seen: &Seen, word: &str, words: &[String]) -> Result<Planned, String> {
    if word == "crossfade" {
        let seconds = words
            .first()
            .and_then(|w| w.trim_end_matches('s').parse::<f32>().ok())
            .filter(|s| (0.0..=12.0).contains(s))
            .ok_or("audio crossfade SECONDS   (0 to 12)")?;
        let (said, plan_words) = if seconds == 0.0 {
            (
                "No crossfade: each track starts as the one before ends.".to_owned(),
                t(
                    "control.plan.media.crossfade_off",
                    "Fade no track into the next: each starts as the one before ends.",
                )
                .to_owned(),
            )
        } else {
            (
                format!("The next track fades in over the last {seconds} s of the one before."),
                tf(
                    "control.plan.media.crossfade",
                    "Fade each track into the next over {seconds} s.",
                    &[("seconds", &seconds.to_string())],
                ),
            )
        };
        let data = json!({ "does": "crossfade", "seconds": seconds });
        // Before the app is ready, said and nothing changed, as always.
        let Some(state) = seen.state else {
            return Ok(planned(Change::Same { said, data: None }, Against::Nothing, plan_words, data));
        };
        let mut library = state.audio.clone();
        library.crossfade = seconds;
        let against = Against::Library(Box::new(state.audio.clone()));
        return Ok(planned(Change::Library { library: Box::new(library), said }, against, plan_words, data));
    }
    let on = match words.first().map(|w| w.to_lowercase()).as_deref() {
        Some("on") => true,
        Some("off") => false,
        _ => return Err(format!("audio {word} on|off")),
    };
    let state = seen.ready()?;
    let mut library = state.audio.clone();
    let said = match word {
        "shuffle" => {
            library.shuffle = on;
            if on {
                "Tracks play in a random order, each once before any plays again."
            } else {
                "Tracks play in order."
            }
        }
        "loop" => {
            library.looping = on;
            match (on, library.through) {
                (true, true) => "The playlist goes round: after the last track, the first plays again.",
                (true, false) => {
                    "The track playing plays again at its end (Play through is off, so it doesn't go on to the next)."
                }
                (false, true) => "The audio stops after the last track.",
                (false, false) => "Each track stops at its end.",
            }
        }
        _ => {
            library.through = on;
            match (on, library.looping) {
                (true, true) => "After a track, the next one plays, and after the last, the first.",
                (true, false) => "After a track, the next one plays, up to the last.",
                (false, true) => "Each track plays again at its end (Loop is on).",
                (false, false) => "Each track stops at its end.",
            }
        }
    };
    let plan_words = match (word, on) {
        ("shuffle", true) => t("control.plan.media.shuffle_on", "Play the tracks in a random order."),
        ("shuffle", false) => t("control.plan.media.shuffle_off", "Play the tracks in order."),
        ("loop", true) => t("control.plan.media.loop_on", "Turn Loop on in the Audio tab."),
        ("loop", false) => t("control.plan.media.loop_off", "Turn Loop off in the Audio tab."),
        (_, true) => t("control.plan.media.through_on", "Turn Play through on in the Audio tab."),
        (_, false) => t("control.plan.media.through_off", "Turn Play through off in the Audio tab."),
    };
    Ok(planned(
        Change::Library { library: Box::new(library), said: said.to_owned() },
        Against::Library(Box::new(state.audio.clone())),
        plan_words.to_owned(),
        json!({ "does": word, "on": on }),
    ))
}

/// `audio playlist new NAME | delete NAME | use NAME | rename NAME to NEW`.
fn audio_playlist_plan(seen: &Seen, word: &str, words: &[String]) -> Result<Planned, String> {
    let usage = "audio playlist new NAME | audio playlist delete NAME | audio playlist use NAME | audio playlist rename NAME to NEW";
    let state = seen.ready()?;
    let names: Vec<String> = state.audio.playlists.iter().map(|playlist| playlist.name.clone()).collect();
    let ids: Vec<Uuid> = state.audio.playlists.iter().map(|playlist| playlist.id).collect();
    let against = Against::Library(Box::new(state.audio.clone()));
    let named = |at: usize| json!({ "number": at + 1, "name": names[at], "id": ids[at] });
    let mut library = state.audio.clone();
    Ok(match word {
        "new" => {
            let name = words.join(" ");
            if name.trim().is_empty() {
                return Err(usage.to_owned());
            }
            let name = name.trim().to_owned();
            if names.iter().any(|other| other.eq_ignore_ascii_case(&name)) {
                return Err(format!("There is an audio playlist called {name} already."));
            }
            let plan_words =
                tf("control.plan.media.audio_playlist_new", "Make the audio playlist {name}.", &[("name", &name)]);
            let data = json!({ "does": "new", "name": name });
            planned(Change::NewAudioPlaylist { name }, against, plan_words, data)
        }
        // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
        "delete" => {
            let name: Vec<String> = words.iter().filter(|word| *word != "--yes").cloned().collect();
            let at = find_by_id("audio playlist", &names, &ids, &name.join(" "))?;
            if names.len() <= 1 {
                return Err(format!("{} is the only audio playlist; there is always one.", names[at]));
            }
            planned(
                Change::DeleteAudioPlaylist { at, name: names[at].clone() },
                against,
                tf(
                    "control.plan.media.audio_playlist_delete",
                    "Delete the audio playlist {name}; its sound files stay.",
                    &[("name", &names[at])],
                ),
                json!({ "does": "delete", "audio_playlist": named(at) }),
            )
        }
        "use" => {
            let at = find_by_id("audio playlist", &names, &ids, &words.join(" "))?;
            library.current = at;
            planned(
                Change::Library {
                    library: Box::new(library),
                    said: format!("The Audio tab shows {}; Add puts tracks there.", names[at]),
                },
                against,
                tf(
                    "control.plan.media.audio_playlist_use",
                    "Show the audio playlist {name} in the Audio tab, where Add puts tracks.",
                    &[("name", &names[at])],
                ),
                json!({ "does": "use", "audio_playlist": named(at) }),
            )
        }
        _ => {
            let (typed, new) = split_at_to(words).ok_or("audio playlist rename NAME to NEW")?;
            let at = find_by_id("audio playlist", &names, &ids, &typed)?;
            let new = new.trim().to_owned();
            if names.iter().enumerate().any(|(other, name)| other != at && name.eq_ignore_ascii_case(&new)) {
                return Err(format!("There is an audio playlist called {new} already."));
            }
            library.playlists[at].name = new.clone();
            planned(
                Change::Library {
                    library: Box::new(library),
                    said: format!("Renamed the audio playlist {} to {new}.", names[at]),
                },
                against,
                tf(
                    "control.plan.media.audio_playlist_rename",
                    "Rename the audio playlist {name} to {new}.",
                    &[("name", &names[at]), ("new", &new)],
                ),
                json!({ "does": "rename", "audio_playlist": named(at), "new": new }),
            )
        }
    })
}

/// `audio track move TRACK to N`, `rename TRACK to NAME` and `remove TRACK`: a track of the
/// playlist the Audio tab shows, dragged to another place, renamed, or taken out (the sound file
/// stays; one playing plays on), as its rows do.
fn track_plan(seen: &Seen, word: &str, words: &[String]) -> Result<Planned, String> {
    let usage = "audio track move TRACK to N | audio track rename TRACK to NAME | audio track remove TRACK";
    let state = seen.ready()?;
    let shown = state.audio.shown();
    let list = shown.name.clone();
    let names: Vec<String> = shown.tracks.iter().map(|track| track.name.clone()).collect();
    let ids: Vec<Uuid> = shown.tracks.iter().map(|track| track.id).collect();
    let found = |typed: &str| {
        find_by_id("track", &names, &ids, typed).map_err(|problem| format!("{problem} The Audio tab shows {list}."))
    };
    let named = |at: usize| json!({ "number": at + 1, "name": names[at], "id": ids[at] });
    let against = Against::Library(Box::new(state.audio.clone()));
    let mut library = state.audio.clone();
    Ok(match word {
        "move" => {
            let (typed, to) = split_at_to(words).ok_or(usage)?;
            let from = found(&typed)?;
            let place = to.trim().parse::<usize>().ok().filter(|place| (1..=names.len()).contains(place));
            let place = place
                .ok_or_else(|| format!("{list} has {} tracks; a track can go at 1 to {}.", names.len(), names.len()))?;
            let tracks = &mut library.shown_mut().tracks;
            let moved = tracks.remove(from);
            tracks.insert(place - 1, moved);
            planned(
                Change::Library {
                    library: Box::new(library),
                    said: format!("Moved {} to place {place} in {list}.", names[from]),
                },
                against,
                tf(
                    "control.plan.media.track_move",
                    "Move {track} to place {place} in {list}.",
                    &[("track", &names[from]), ("place", &place.to_string()), ("list", &list)],
                ),
                json!({ "does": "move", "track": named(from), "place": place, "list": list }),
            )
        }
        "rename" => {
            let (typed, new) = split_at_to(words).ok_or(usage)?;
            let at = found(&typed)?;
            let new = new.trim().to_owned();
            library.shown_mut().tracks[at].name = new.clone();
            planned(
                Change::Library {
                    library: Box::new(library),
                    said: format!("Renamed {} to {new} in {list}.", names[at]),
                },
                against,
                tf(
                    "control.plan.media.track_rename",
                    "Rename {track} to {new} in {list}.",
                    &[("track", &names[at]), ("new", &new), ("list", &list)],
                ),
                json!({ "does": "rename", "track": named(at), "new": new, "list": list }),
            )
        }
        _ => {
            let at = found(&words.join(" "))?;
            planned(
                Change::Player {
                    request: AudioRequest::Remove(ids[at]),
                    said: format!("Took {} out of {list}; the sound file stays.", names[at]),
                },
                against,
                tf(
                    "control.plan.media.track_remove",
                    "Take {track} out of {list}; its sound file stays.",
                    &[("track", &names[at]), ("list", &list)],
                ),
                json!({ "does": "remove", "track": named(at), "list": list }),
            )
        }
    })
}

/// A media playlist by its name or `#ID`, as `App::with_named` finds one.
fn media_playlist_named(seen: &Seen, typed: &str) -> Result<usize, String> {
    let state = seen.ready()?;
    let names: Vec<String> = state.media_playlists.iter().map(|playlist| playlist.name.clone()).collect();
    let ids: Vec<Uuid> = state.media_playlists.iter().map(|playlist| playlist.id).collect();
    find_by_id("media playlist", &names, &ids, typed)
}

/// Bin items by their names, each with its file and name, as the media playlists name them.
fn picked(seen: &Seen, items: &[String]) -> Result<Vec<(PathBuf, String)>, String> {
    items
        .iter()
        .map(|typed| {
            let at = find_media(seen.bin, typed)?;
            Ok((seen.bin[at].path.clone(), seen.bin[at].name.clone()))
        })
        .collect()
}

/// `media-playlist new|add|remove|off|on|seconds|item-seconds|announce|follow|delete …`.
fn media_playlist_plan(seen: &Seen, word: &str, words: &[String]) -> Result<Planned, String> {
    let split = crate::service_cli::split_at_word;
    match word {
        "new" => {
            let name = words.join(" ");
            if name.trim().is_empty() {
                return Err("media-playlist new NAME".to_owned());
            }
            let state = seen.ready()?;
            let name = name.trim().to_owned();
            if state.media_playlists.iter().any(|playlist| playlist.name.eq_ignore_ascii_case(&name)) {
                return Err(format!("There is a media playlist called {name} already."));
            }
            let plan_words =
                tf("control.plan.media.playlist_new", "Make the media playlist {name}.", &[("name", &name)]);
            let data = json!({ "does": "new", "name": name });
            Ok(planned(
                Change::NewMediaPlaylist { name },
                Against::MediaPlaylists(state.media_playlists.clone()),
                plan_words,
                data,
            ))
        }
        "add" | "remove" => {
            let add = word == "add";
            let keyword = if add { "to" } else { "from" };
            match split(words, keyword) {
                (items, Some(list)) if !items.is_empty() => items_plan(seen, items, &list, add),
                _ => Err(format!(
                    "media-playlist {word} ITEM… {keyword} PLAYLIST   (media bin items by name; quote names with spaces)"
                )),
            }
        }
        "off" | "on" => match split(words, "in") {
            (items, Some(list)) if !items.is_empty() => switch_items_plan(seen, items, &list, word == "off"),
            _ => Err(format!(
                "media-playlist {word} ITEM… in PLAYLIST   (media bin items by name; quote names with spaces)"
            )),
        },
        "seconds" => match words {
            [name @ .., seconds] if !name.is_empty() => seconds_plan(seen, &name.join(" "), &[], seconds),
            _ => Err("media-playlist seconds PLAYLIST N|usual   (how long it shows each picture)".to_owned()),
        },
        "item-seconds" => match words {
            [rest @ .., seconds] => match split(rest, "in") {
                (items, Some(list)) if !items.is_empty() => seconds_plan(seen, &list, items, seconds),
                _ => Err("media-playlist item-seconds ITEM… in PLAYLIST N|usual".to_owned()),
            },
            [] => Err("media-playlist item-seconds ITEM… in PLAYLIST N|usual".to_owned()),
        },
        "announce" => match words {
            [name @ .., to] if !name.is_empty() && matches!(to.to_lowercase().as_str(), "on" | "off") => {
                announce_plan(seen, &name.join(" "), to.eq_ignore_ascii_case("on"))
            }
            _ => Err("media-playlist announce PLAYLIST on|off".to_owned()),
        },
        "follow" => match words {
            [name @ .., folder] if !name.is_empty() => follow_plan(seen, &name.join(" "), folder),
            _ => Err("media-playlist follow PLAYLIST FOLDER|off".to_owned()),
        },
        _ => {
            let yes = words.iter().any(|word| word == "--yes");
            let name: Vec<String> = words.iter().filter(|word| *word != "--yes").cloned().collect();
            let at = media_playlist_named(seen, &name.join(" "))?;
            let state = seen.ready()?;
            let playlist = &state.media_playlists[at];
            Ok(planned(
                Change::DeleteMediaPlaylist { at, name: playlist.name.clone(), yes },
                Against::MediaPlaylists(state.media_playlists.clone()),
                tf(
                    "control.plan.media.playlist_delete",
                    "Delete the media playlist {name}; its pictures and videos stay in the bin.",
                    &[("name", &playlist.name)],
                ),
                json!({
                    "does": "delete",
                    "media_playlist": { "number": at + 1, "name": playlist.name, "id": playlist.id },
                    "yes": yes,
                }),
            ))
        }
    }
}

/// A media playlist changed, as it would be: its plan.
fn playlist_planned(
    state: &HomeState,
    at: usize,
    playlist: crate::media::Playlist,
    said: String,
    (plan_words, data): (String, Value),
) -> Planned {
    let mut data = data;
    let was = &state.media_playlists[at];
    data["media_playlist"] = json!({ "number": at + 1, "name": was.name, "id": was.id });
    let follows = playlist.folder.is_some() && playlist.folder != was.folder;
    planned(
        Change::MediaPlaylist { at, playlist: Box::new(playlist), said, follows },
        Against::MediaPlaylists(state.media_playlists.clone()),
        plan_words,
        data,
    )
}

/// `media-playlist add|remove ITEM… to|from NAME`.
fn items_plan(seen: &Seen, items: &[String], list: &str, add: bool) -> Result<Planned, String> {
    let at = media_playlist_named(seen, list)?;
    let picked = picked(seen, items)?;
    let state = seen.ready()?;
    let mut playlist = state.media_playlists[at].clone();
    let mut done = Vec::new();
    for (path, name) in picked {
        if playlist.has(&path) != add {
            playlist.toggle(&path);
            done.push(name);
        }
    }
    let list = playlist.name.clone();
    if done.is_empty() {
        return Err(format!(
            "Nothing changed: {}.",
            if add { format!("in {list} already") } else { format!("not in {list}") }
        ));
    }
    let names = done.join(", ");
    let (said, plan_words) = if add {
        (
            format!("Added to {list}: {names}."),
            tf(
                "control.plan.media.playlist_add",
                "Add to the media playlist {list}: {items}.",
                &[("list", &list), ("items", &names)],
            ),
        )
    } else {
        (
            format!("Took out of {list}: {names}."),
            tf(
                "control.plan.media.playlist_remove",
                "Take out of the media playlist {list}: {items}.",
                &[("list", &list), ("items", &names)],
            ),
        )
    };
    let data = json!({ "does": if add { "add" } else { "remove" }, "items": done });
    Ok(playlist_planned(state, at, playlist, said, (plan_words, data)))
}

/// `media-playlist off|on ITEM… in NAME`: items of it switched off (passed over when it plays,
/// and still in it) or on again.
fn switch_items_plan(seen: &Seen, items: &[String], list: &str, off: bool) -> Result<Planned, String> {
    let at = media_playlist_named(seen, list)?;
    let picked = picked(seen, items)?;
    let state = seen.ready()?;
    let mut playlist = state.media_playlists[at].clone();
    let list = playlist.name.clone();
    if let Some((_, name)) = picked.iter().find(|(path, _)| !playlist.has(path)) {
        return Err(format!("{name} isn't in the media playlist {list}."));
    }
    let done: Vec<String> =
        picked.into_iter().filter(|(path, _)| playlist.set_off(path, off)).map(|(_, name)| name).collect();
    if done.is_empty() {
        return Err(format!("Nothing changed: {} in {list} already.", if off { "off" } else { "on" }));
    }
    let names = done.join(", ");
    let (said, plan_words) = if off {
        (
            format!("Off in {list} (passed over when it plays): {names}."),
            tf(
                "control.plan.media.playlist_off",
                "Switch off in the media playlist {list}: {items}.",
                &[("list", &list), ("items", &names)],
            ),
        )
    } else {
        (
            format!("On again in {list}: {names}."),
            tf(
                "control.plan.media.playlist_on",
                "Switch on again in the media playlist {list}: {items}.",
                &[("list", &list), ("items", &names)],
            ),
        )
    };
    let data = json!({ "does": if off { "off" } else { "on" }, "items": done });
    Ok(playlist_planned(state, at, playlist, said, (plan_words, data)))
}

/// `media-playlist seconds NAME N|usual` (how long the playlist shows each picture) and
/// `media-playlist item-seconds ITEM… in NAME N|usual` (pictures and videos with a time of
/// their own; `usual` gives a picture the playlist's time again and has a video play to its end).
fn seconds_plan(seen: &Seen, list: &str, items: &[String], typed: &str) -> Result<Planned, String> {
    let longest = crate::media::LONGEST_PICTURE;
    let seconds = match typed.parse::<u32>() {
        _ if typed.eq_ignore_ascii_case("usual") => None,
        Ok(seconds) if (1..=longest).contains(&seconds) => Some(seconds),
        _ => {
            return Err(format!(
                "An item's time is a whole number of seconds from 1 to {longest}, or usual, not {typed}."
            ));
        }
    };
    let at = media_playlist_named(seen, list)?;
    let picked = picked(seen, items)?;
    let state = seen.ready()?;
    let mut playlist = state.media_playlists[at].clone();
    let list = playlist.name.clone();
    if let Some((_, name)) = picked.iter().find(|(path, _)| !playlist.has(path)) {
        return Err(format!("{name} isn't in the media playlist {list}."));
    }
    if picked.is_empty() {
        playlist.seconds = seconds;
        let shown = seconds.unwrap_or(crate::media::PICTURE_SECONDS);
        let said = format!("{list} shows each picture for {shown} seconds.");
        let plan_words = tf(
            "control.plan.media.playlist_seconds",
            "Have the media playlist {list} show each picture for {seconds} seconds.",
            &[("list", &list), ("seconds", &shown.to_string())],
        );
        let data = json!({ "does": "seconds", "seconds": seconds });
        return Ok(playlist_planned(state, at, playlist, said, (plan_words, data)));
    }
    let usual = playlist.seconds.unwrap_or(crate::media::PICTURE_SECONDS);
    let names = |video: bool| -> Vec<String> {
        let of_kind = picked.iter().filter(|(path, _)| crate::media::is_video(path) == video);
        of_kind.map(|(_, name)| name.clone()).collect()
    };
    let (pictures, videos) = (names(false), names(true));
    for (path, _) in &picked {
        playlist.set_own_seconds(path, seconds);
    }
    // Said for each kind picked: a video's time is the most it is shown.
    let mut said = Vec::new();
    match seconds {
        Some(seconds) => {
            if !pictures.is_empty() {
                said.push(format!("In {list}, shown for {seconds} seconds: {}.", pictures.join(", ")));
            }
            if !videos.is_empty() {
                let names = videos.join(", ");
                said.push(format!(
                    "In {list}, shown for {seconds} seconds, or to its end if that comes first: {names}."
                ));
            }
        }
        None => {
            if !pictures.is_empty() {
                let names = pictures.join(", ");
                said.push(format!("In {list}, shown for the playlist's {usual} seconds again: {names}."));
            }
            if !videos.is_empty() {
                said.push(format!("In {list}, played to its end again: {}.", videos.join(", ")));
            }
        }
    }
    let all: Vec<String> = picked.iter().map(|(_, name)| name.clone()).collect();
    let plan_words = match seconds {
        Some(seconds) => tf(
            "control.plan.media.item_seconds",
            "In the media playlist {list}, show for {seconds} seconds: {items}.",
            &[("list", &list), ("seconds", &seconds.to_string()), ("items", &all.join(", "))],
        ),
        None => tf(
            "control.plan.media.item_seconds_usual",
            "In the media playlist {list}, give back their usual time: {items}.",
            &[("list", &list), ("items", &all.join(", "))],
        ),
    };
    let data = json!({ "does": "item_seconds", "seconds": seconds, "items": all });
    Ok(playlist_planned(state, at, playlist, said.join(" "), (plan_words, data)))
}

/// `media-playlist announce NAME on|off`: whether it always plays on the Announcements layer,
/// however it is started.
fn announce_plan(seen: &Seen, name: &str, on: bool) -> Result<Planned, String> {
    let at = media_playlist_named(seen, name)?;
    let state = seen.ready()?;
    let mut playlist = state.media_playlists[at].clone();
    let list = playlist.name.clone();
    playlist.announce = on;
    let (said, plan_words) = if on {
        (
            format!("{list} always plays on the Announcements layer."),
            tf(
                "control.plan.media.playlist_announce",
                "Have the media playlist {list} always play on the Announcements layer.",
                &[("list", &list)],
            ),
        )
    } else {
        (
            format!("{list} no longer always plays on the Announcements layer."),
            tf(
                "control.plan.media.playlist_announce_off",
                "Have the media playlist {list} no longer always play on the Announcements layer.",
                &[("list", &list)],
            ),
        )
    };
    let data = json!({ "does": "announce", "on": on });
    Ok(playlist_planned(state, at, playlist, said, (plan_words, data)))
}

/// `media-playlist follow NAME FOLDER|off`.
fn follow_plan(seen: &Seen, name: &str, folder: &str) -> Result<Planned, String> {
    let at = media_playlist_named(seen, name)?;
    let following = if folder.eq_ignore_ascii_case("off") {
        None
    } else {
        seen.here.clone()?;
        let path = PathBuf::from(folder);
        // Whether it is a folder; nothing in it is read until it is followed.
        if !path.is_dir() {
            return Err(format!("There is no folder {folder}."));
        }
        Some(path)
    };
    let state = seen.ready()?;
    let mut playlist = state.media_playlists[at].clone();
    let list = playlist.name.clone();
    playlist.folder = following.clone();
    let (said, plan_words) = match &following {
        Some(path) => {
            let folder =
                path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
            (
                format!("{list} follows {folder}: its pictures and videos come and go with the folder's."),
                tf(
                    "control.plan.media.playlist_follow",
                    "Have the media playlist {list} follow the folder {folder}.",
                    &[("list", &list), ("folder", &folder)],
                ),
            )
        }
        None => (
            format!("{list} no longer follows a folder."),
            tf(
                "control.plan.media.playlist_follow_off",
                "Have the media playlist {list} follow no folder.",
                &[("list", &list)],
            ),
        ),
    };
    let data = json!({ "does": "follow", "folder": following });
    let mut planned = playlist_planned(state, at, playlist, said, (plan_words, data));
    // Followed again, its folder is read again at once, as always.
    if let Change::MediaPlaylist { follows, .. } = &mut planned.change {
        *follows = following.is_some();
    }
    Ok(planned)
}

/// `media next|previous`: the next or previous picture or video in the media bin behind the
/// words. One that can't be shown now (missing, not readable, an input that isn't there) is passed
/// over; with no other to show, it is refused as `media show` refuses the first passed over.
fn step_plan(seen: &Seen, forward: bool) -> Result<Planned, String> {
    let count = seen.bin.len();
    if count == 0 {
        return Err("The media bin is empty.".to_owned());
    }
    let first = match seen.asked_last() {
        Some(at) if forward => (at + 1) % count,
        Some(at) => (at + count - 1) % count,
        None => 0,
    };
    let refusal = |at: usize| seen.state.and_then(|state| state.media_refusal(&seen.bin[at]));
    let to = match refusal(first) {
        None => first,
        Some(why) => (1..count)
            .map(|on| if forward { (first + on) % count } else { (first + count - on) % count })
            .find(|at| seen.asked_last() != Some(*at) && refusal(*at).is_none())
            .ok_or(why)?,
    };
    let name = &seen.bin[to].name;
    Ok(planned(
        Change::StepBin { to, said: format!("Showing {name} behind the words.") },
        Against::Shown(seen.bin.iter().map(|item| item.id).collect(), seen.asked_last()),
        tf("control.plan.media.show", "Show {item} behind the words.", &[("item", name)]),
        json!({ "does": "show", "item": item_json(seen.bin, to) }),
    ))
}

/// `media set ITEM scaling=fit|fill|stretch loop=on|off`: how a picture or video fills the
/// screen.
fn look_plan(seen: &Seen, words: &[String]) -> Result<Planned, String> {
    let usage = "media set ITEM scaling=fit|fill|stretch loop=on|off";
    let settings: Vec<&String> = words.iter().filter(|w| w.contains('=')).collect();
    let name: Vec<&String> = words.iter().filter(|w| !w.contains('=')).collect();
    if settings.is_empty() || name.is_empty() {
        return Err(usage.to_owned());
    }
    let at = find_media(seen.bin, &name.iter().map(|w| w.as_str()).collect::<Vec<_>>().join(" "))?;
    let item = &seen.bin[at];
    let (mut fit, mut looping) = (None, item.looping);
    let video = crate::media::is_video(&item.path);
    for setting in &settings {
        let (key, value) = setting.split_once('=').unwrap_or_default();
        match key.to_lowercase().as_str() {
            "scaling" | "fit" => {
                fit = Some(match value.to_lowercase().as_str() {
                    "fit" => ImageFit::Fit,
                    "fill" => ImageFit::Fill,
                    "stretch" => ImageFit::Stretch,
                    other => return Err(format!("scaling is fit, fill or stretch, not {other}.")),
                })
            }
            "loop" if !video => return Err(format!("{} is a picture: loop is for videos.", item.name)),
            "loop" => looping = crate::show_cli::on_off(Some(&value.to_owned()))?,
            other => return Err(format!("{other} isn't a media setting: scaling, loop.")),
        }
    }
    // (Nothing for a new video whose size isn't known yet: that chooses it.)
    let known = fit.or_else(|| (!video || !item.fit_by_shape).then_some(item.fit));
    let word = known.map(|fit| match fit {
        ImageFit::Fit => "fit",
        ImageFit::Fill => "fill",
        ImageFit::Stretch => "stretch",
    });
    let mut set: Vec<String> = word.map(|word| format!("scaling={word}")).into_iter().collect();
    if video {
        set.push(format!("loop={}", if looping { "on" } else { "off" }));
    }
    Ok(planned(
        Change::Look { at, fit, looping },
        Against::Bin(seen.bin.to_vec()),
        tf(
            "control.plan.media.look",
            "Set how {item} fills the screen: {settings}.",
            &[("item", &item.name), ("settings", &set.join(", "))],
        ),
        json!({ "does": "look", "item": item_json(seen.bin, at), "scaling": word, "loop": video.then_some(looping) }),
    ))
}

/// `media move ITEM earlier|later | media move ITEM to N`: the bin's own order, which All Media
/// shows: one place left or right, as the tile's menu moves it, or to a place by its number.
fn move_plan(seen: &Seen, words: &[String]) -> Result<Planned, String> {
    const USAGE: &str = "media move ITEM earlier|later | media move ITEM to N";
    let count = seen.bin.len();
    // The item, the slot the bin's move takes, and its place after, from 1.
    let (at, slot, place) = match words {
        [item @ .., to, place] if to.eq_ignore_ascii_case("to") && !item.is_empty() => {
            let at = find_media(seen.bin, &item.join(" "))?;
            let place: usize = place.parse().map_err(|_| USAGE.to_owned())?;
            if !(1..=count).contains(&place) {
                return Err(format!("The media bin has {count} items; there is no place {place}."));
            }
            // After the item now at that place when it is moving right.
            (at, if place - 1 > at { place } else { place - 1 }, place)
        }
        [item @ .., way] if !item.is_empty() => {
            let at = find_media(seen.bin, &item.join(" "))?;
            let right = match way.to_lowercase().as_str() {
                "left" | "earlier" => false,
                "right" | "later" => true,
                _ => return Err(USAGE.to_owned()),
            };
            match (right, at) {
                (false, 0) => return Err(format!("{} is already first.", seen.bin[at].name)),
                (true, at) if at + 1 == count => return Err(format!("{} is already last.", seen.bin[at].name)),
                (false, at) => (at, at - 1, at),
                (true, at) => (at, at + 2, at + 2),
            }
        }
        _ => return Err(USAGE.to_owned()),
    };
    let item = &seen.bin[at];
    Ok(planned(
        Change::MoveInBin { at, slot, id: item.id, name: item.name.clone() },
        Against::Bin(seen.bin.to_vec()),
        tf(
            "control.plan.media.move",
            "Move {item} to place {place} in the media bin.",
            &[("item", &item.name), ("place", &place.to_string())],
        ),
        json!({ "does": "move", "item": item_json(seen.bin, at), "place": place }),
    ))
}

/// `media delete ITEM… [--yes]`: one, or several (`1,3,5`, `2-4`, `#ID`s), each found before
/// anything goes.
fn delete_plan(seen: &Seen, args: &[String]) -> Result<Planned, String> {
    let yes = args.iter().any(|w| w == "--yes");
    let words: Vec<String> = args.get(2..).unwrap_or_default().iter().filter(|w| *w != "--yes").cloned().collect();
    let several = super::ids::picks(&words).is_some_and(|picks| super::ids::names_several(&picks));
    let places = find_media_many(seen.bin, &words)
        .map_err(|problem| if several { format!("{problem} Nothing was deleted.") } else { problem })?;
    let items: Vec<(Uuid, String)> = places.iter().map(|at| (seen.bin[*at].id, seen.bin[*at].name.clone())).collect();
    let names: Vec<&str> = items.iter().map(|(_, name)| name.as_str()).collect();
    // One sent from a page goes with its file (`media::UPLOADS`).
    let uploads = crate::media::uploads_folder();
    let sent =
        places.iter().any(|at| uploads.as_deref().is_some_and(|dir| crate::media::is_sent(&seen.bin[*at].path, dir)));
    let plan_words = if sent {
        tf(
            "control.plan.media.delete_sent",
            "Delete from the media bin: {items}. Files sent from a page are deleted too; any others stay where they are.",
            &[("items", &names.join(", "))],
        )
    } else {
        tf(
            "control.plan.media.delete",
            "Delete from the media bin: {items}. The files stay where they are.",
            &[("items", &names.join(", "))],
        )
    };
    let used = seen
        .state
        .zip(seen.show)
        .and_then(|(state, show)| crate::removed::media_still_used(show, seen.themes, state, &places));
    let plan_words = match &used {
        Some(used) => format!("{plan_words} {used}"),
        None => plan_words,
    };
    let mut data = json!({
        "does": "delete",
        "items": places.iter().map(|at| item_json(seen.bin, *at)).collect::<Vec<_>>(),
        "yes": yes,
    });
    if let Some(used) = &used {
        data["used"] = json!(used);
    }
    Ok(planned(Change::DeleteFromBin { places, items, yes, used }, Against::Bin(seen.bin.to_vec()), plan_words, data))
}

/// The media bin's tile for a video input, by its name or number: refused for a picture or a
/// video.
pub(crate) fn input_tile(bin: &[MediaItem], typed: &str) -> Result<(Uuid, MediaItem), String> {
    let at = find_media(bin, typed)?;
    let item = bin[at].clone();
    if item.ndi.is_none() {
        return Err(format!(
            "{} isn\u{2019}t a video input: media input works on the bin\u{2019}s input tiles.",
            item.name
        ));
    }
    Ok((item.id, item))
}

/// `media input rename ITEM [to NAME]`: the tile's name; left out, its input's own name again
/// (as the rename field emptied).
fn rename_tile_plan(seen: &Seen, words: &[String]) -> Result<Planned, String> {
    let (item, name) = match words.iter().position(|word| word.eq_ignore_ascii_case("to")) {
        Some(at) => (words[..at].join(" "), words[at + 1..].join(" ")),
        None => (words.join(" "), String::new()),
    };
    let (id, item) = input_tile(seen.bin, &item)?;
    let becomes = match name.trim() {
        "" => item.ndi.as_ref().map(crate::media::NdiEntry::usual_name).unwrap_or_default(),
        typed => typed.to_owned(),
    };
    let plan_words = if becomes == item.name {
        t("control.plan.media.nothing", "Change nothing: it is so already.").to_owned()
    } else {
        tf("control.plan.media.tile_rename", "Rename {item} to {name}.", &[("item", &item.name), ("name", &becomes)])
    };
    let data = json!({ "does": "rename", "item": { "name": item.name, "id": id }, "name": becomes });
    Ok(planned(Change::RenameTile { id, was: item.name, name }, Against::Bin(seen.bin.to_vec()), plan_words, data))
}

/// `media input mute ITEM on|off`: the input's sound, kept with its tile: whether it is heard
/// when its input is up.
fn mute_tile_plan(seen: &Seen, words: &[String]) -> Result<Planned, String> {
    let muted = match words.last().map(|word| word.to_lowercase()).as_deref() {
        Some("on") => true,
        Some("off") => false,
        _ => return Err(crate::control::INPUT_USAGE.to_owned()),
    };
    let (id, item) = input_tile(seen.bin, &words[..words.len() - 1].join(" "))?;
    let data = json!({ "item": item.name, "id": id.to_string(), "muted": muted });
    let said = |muted| if muted { "muted" } else { "heard" };
    let against = Against::Bin(seen.bin.to_vec());
    if item.ndi.as_ref().is_some_and(|ndi| ndi.muted == muted) {
        return Ok(same(format!("{}\u{2019}s sound is {} already.", item.name, said(muted)), Some(data), against));
    }
    let plan_words = if muted {
        tf("control.plan.media.tile_mute", "Mute {item}'s sound.", &[("item", &item.name)])
    } else {
        tf("control.plan.media.tile_unmute", "Let {item}'s sound be heard.", &[("item", &item.name)])
    };
    let said = format!("{}\u{2019}s sound is {} now.", item.name, said(muted));
    let shown = json!({ "does": "mute", "item": { "name": item.name, "id": id }, "muted": muted });
    Ok(planned(Change::Tile { request: MediaRequest::NdiMute(id, muted), said, data }, against, plan_words, shown))
}

/// `video level N`: every video's level, on either layer; `None` for `video level` alone, which
/// reads it, and for every other `video` command.
fn level_plan(args: &[String]) -> Option<Result<Planned, String>> {
    let (args, layer) = match crate::show_cli::video_layer(args) {
        Ok(found) => found,
        Err(problem) => return Some(Err(problem)),
    };
    if layer.is_some() {
        return Some(Err(
            "The level is every video's, on either layer: video level [0-100], without --layer.".to_owned()
        ));
    }
    let usage = "video level [0-100]";
    Some(match args.as_slice() {
        [_, _] => return None,
        [_, _, typed] => typed
            .trim_end_matches('%')
            .parse::<u8>()
            .ok()
            .filter(|level| *level <= 100)
            .ok_or_else(|| usage.to_owned())
            .map(|level| {
                planned(
                    Change::VideoLevel(level),
                    Against::Nothing,
                    tf(
                        "control.plan.media.video_level",
                        "Set every video's level to {level}.",
                        &[("level", &level.to_string())],
                    ),
                    json!({ "does": "video_level", "level": level }),
                )
            }),
        _ => Err(usage.to_owned()),
    })
}

/// The reply of `video play` (`true`) or `video pause` when the video does that already.
fn playing_already(playing: bool) -> &'static str {
    if playing { "The video is playing already." } else { "The video is paused already." }
}

/// The reply when a video asked to play or pause does so already, `playing` as it is now: asked
/// again as the plan is carried out, for a video ends by itself.
fn done_already(request: VideoRequest, playing: Option<bool>) -> Option<&'static str> {
    match request {
        VideoRequest::Playing(on) if playing == Some(on) => Some(playing_already(on)),
        _ => None,
    }
}

/// `video play|pause|restart|seek|loop|mute|end|starts-at|ends-at [--layer media|announcements]`,
/// asked of a layer's video as the preview block's row's keys ask it: the media layer's unless
/// `--layer` names the other, and for `mute` without it, the video the row's SOUND key mutes
/// (with none on the media layer, the input tile behind the words).
fn video_plan(seen: &Seen, args: &[String]) -> Result<Planned, String> {
    use crate::show_cli::{VIDEO_USAGE as USAGE, on_off};
    use sp_model::VideoEnd;
    let (args, layer) = crate::show_cli::video_layer(args)?;
    let word = args.get(1).map(|word| word.to_lowercase()).unwrap_or_default();
    let mute = word == "mute";
    let layer = match layer {
        Some(layer) => layer,
        None if mute => seen.videos.row.unwrap_or(RowVideo::Media),
        None => RowVideo::Media,
    };
    if layer == RowVideo::Media
        && mute
        && seen.videos.media.live.is_none()
        && let Some(id) = seen.videos.ndi
    {
        let muted = on_off(args.get(2))?;
        let words = if muted {
            t("control.plan.media.ndi_mute", "Mute the NDI item's sound.")
        } else {
            t("control.plan.media.ndi_unmute", "Let the NDI item's sound be heard.")
        };
        let against = Against::Shown(seen.bin.iter().map(|item| item.id).collect(), seen.asked_last());
        let data = json!({ "does": "mute", "id": id, "muted": muted });
        return Ok(planned(Change::NdiMute { id, muted }, against, words.to_owned(), data));
    }
    let (none, code) = match layer {
        RowVideo::Media => ("No video is playing behind the words.", "media"),
        RowVideo::Announcement => ("No video is playing on the Announcements layer.", "announcements"),
    };
    let video = seen.videos.on(layer);
    let Some((playing, position, length)) = video.player else { return Err(none.to_owned()) };
    let live = video.live;
    let against = Against::Video(layer, video.id);
    let data = |does: &str, more: Value| {
        // Not its name: a device paired as buttons plans these too, and `video status`, which
        // tells it, is refused to that role.
        let mut data = json!({ "does": does, "layer": code });
        if let (Some(fields), Some(more)) = (data.as_object_mut(), more.as_object()) {
            fields.extend(more.clone());
        }
        data
    };
    let end_words =
        |end: VideoEnd| tf("control.plan.media.video_end", "At the video's end: {end}.", &[("end", end.code())]);
    let (request, said, words, data) = match word.as_str() {
        "end" => {
            let end = match args.get(2).map(String::as_str) {
                Some("stop") => VideoEnd::Stop,
                Some("clear") => VideoEnd::Clear,
                Some("loop") => VideoEnd::Loop,
                Some("next") => VideoEnd::Next,
                _ => return Err(USAGE.to_owned()),
            };
            let data = data("end_action", json!({ "end": end.code() }));
            (VideoRequest::EndAction(end), String::new(), end_words(end), data)
        }
        point @ ("starts-at" | "ends-at") => {
            let live = live.ok_or(none)?;
            let at = match args.get(2).map(String::as_str) {
                Some("reset") => None,
                Some("here") => Some(position),
                Some(seconds) => Some(seconds.parse::<f64>().ok().filter(|seconds| seconds.is_finite()).ok_or(USAGE)?),
                None => return Err(USAGE.to_owned()),
            };
            let starts = point == "starts-at";
            if let Some(at) = at {
                let (start, end) = live.bounds();
                let valid = if starts {
                    at >= 0.0 && end.is_some_and(|end| at < end)
                } else {
                    at > start && live.duration.is_some_and(|duration| at <= duration)
                };
                if !valid {
                    return Err(
                        "The point must be inside the video and leave time between its start and end.".to_owned()
                    );
                }
            }
            let (request, label) =
                if starts { (VideoRequest::StartsAt(at), "Starts at") } else { (VideoRequest::EndsAt(at), "Ends at") };
            let said = at.map_or_else(|| format!("{label}: reset."), |at| format!("{label}: {at:.2} s."));
            let seconds = at.map(|at| format!("{at:.2}"));
            let words = match (starts, &seconds) {
                (true, Some(seconds)) => {
                    tf("control.plan.media.video_starts_at", "Start the video at {seconds} s.", &[("seconds", seconds)])
                }
                (true, None) => {
                    t("control.plan.media.video_starts_reset", "Start the video at its own start.").to_owned()
                }
                (false, Some(seconds)) => {
                    tf("control.plan.media.video_ends_at", "End the video at {seconds} s.", &[("seconds", seconds)])
                }
                (false, None) => t("control.plan.media.video_ends_reset", "End the video at its own end.").to_owned(),
            };
            let data = data(if starts { "starts_at" } else { "ends_at" }, json!({ "at": at }));
            (request, said, words, data)
        }
        "play" if playing => return Ok(same(playing_already(true).to_owned(), None, against)),
        "pause" if !playing => return Ok(same(playing_already(false).to_owned(), None, against)),
        "play" => {
            let words = t("control.plan.media.video_play", "Play the video.").to_owned();
            (VideoRequest::Playing(true), "Playing the video.".to_owned(), words, data("play", json!({})))
        }
        "pause" => {
            let words = t("control.plan.media.video_pause", "Pause the video.").to_owned();
            (VideoRequest::Playing(false), "Paused the video.".to_owned(), words, data("pause", json!({})))
        }
        "restart" => {
            let words = t("control.plan.media.video_restart", "Play the video from its start.").to_owned();
            (VideoRequest::Restart, "The video starts again.".to_owned(), words, data("restart", json!({})))
        }
        "seek" => {
            let to: f64 = args.get(2).and_then(|w| w.parse().ok()).filter(|s: &f64| *s >= 0.0).ok_or(USAGE)?;
            match length {
                None => {
                    return Err(
                        "The video's length isn't known yet (it has only just started); try again in a moment."
                            .to_owned(),
                    );
                }
                Some(length) if to > length => return Err(format!("The video is {length:.0} seconds long.")),
                Some(_) => {}
            }
            let to = live.map_or(to, |live| live.clamp(to));
            let shown = format!("{to:.1}");
            let shown = shown.trim_end_matches(".0");
            let words =
                tf("control.plan.media.video_seek", "Move the video to {seconds} seconds.", &[("seconds", shown)]);
            let said = format!("The video is at {shown} seconds.");
            (VideoRequest::Seek(to), said, words, data("seek", json!({ "to": to })))
        }
        "loop" => {
            let end = VideoEnd::from_looping(on_off(args.get(2))?);
            let data = data("end_action", json!({ "end": end.code() }));
            (VideoRequest::EndAction(end), String::new(), end_words(end), data)
        }
        "mute" => {
            let on = on_off(args.get(2))?;
            let words = if on {
                t("control.plan.media.video_mute", "Mute the video's sound.")
            } else {
                t("control.plan.media.video_unmute", "Let the video's sound be heard.")
            };
            let said = format!("The video's sound is {}.", if on { "off" } else { "on" });
            (VideoRequest::Muted(on), said, words.to_owned(), data("mute", json!({ "muted": on })))
        }
        _ => return Err(USAGE.to_owned()),
    };
    Ok(planned(Change::Video { layer, request, said }, against, words, data))
}

impl crate::App {
    /// A media plan carried out, as its handler always carried it out, and its reply.
    pub(crate) fn media_carry_out(&mut self, change: Change) -> Result<Reply, String> {
        match change {
            Change::Library { library, said } => {
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                state.audio = *library;
                state.audio_changed = true;
                Ok(Reply::done(said))
            }
            Change::NewAudioPlaylist { name } => {
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                state.audio.playlists.push(crate::audio::Playlist::new(name.clone()));
                state.audio_changed = true;
                Ok(Reply::done(format!("Made the audio playlist {name}.")))
            }
            Change::DeleteAudioPlaylist { at, name } => {
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                if !state.delete_audio_playlist(at) {
                    return Err(format!("{name} is the only audio playlist; there is always one."));
                }
                Ok(Reply::done(format!("Deleted the audio playlist {name}; the sound files stay.")))
            }
            Change::Player { request, said } => {
                self.with_state(|state| state.audio_request = Some(request));
                self.handle_audio();
                Ok(Reply::done(said))
            }
            Change::Same { said, data: Some(data) } => Ok(Reply::with(said, data)),
            Change::Same { said, data: None } => Ok(Reply::done(said)),
            Change::NewMediaPlaylist { name } => {
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                state.media_playlists.push(crate::media::Playlist::new(name.clone()));
                state.media_playlists_changed = true;
                Ok(Reply::done(format!("Made the media playlist {name}.")))
            }
            Change::MediaPlaylist { at, playlist, said, follows } => {
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                let let_go = (state.media_playlists[at].announce && !playlist.announce).then_some(playlist.id);
                state.media_playlists[at] = *playlist;
                state.media_playlists_changed = true;
                if let Some(id) = let_go {
                    crate::announcements::clicks_let_go(state, id);
                }
                if follows {
                    self.check_folders(true);
                }
                Ok(Reply::done(said))
            }
            Change::DeleteMediaPlaylist { at, name, yes } => {
                if !yes {
                    return Err(format!(
                        "This deletes the media playlist {name} (its pictures and videos stay in the bin). Add --yes to do it."
                    ));
                }
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                state.media_playlists.remove(at);
                state.media_playlists_changed = true;
                Ok(Reply::done(format!("Deleted the media playlist {name}.")))
            }
            Change::StopMediaPlaylist => {
                let behind = self.playlist_goes_behind();
                if self.stop_media_playlist_or_announced() {
                    return Ok(Reply::done(
                        "Stopped the media playlist on the Announcements layer; the layer is clear.",
                    ));
                }
                let state = self.running.as_ref().map(|running| &running.home_state);
                Ok(Reply::done(stopped_words(behind, state.and_then(crate::announcements::playlist_up))))
            }
            Change::StepBin { to, said } => {
                // As `media show`: an NDI source asked for while NDI is being made ready is kept,
                // and shown once it is; one that can't be shown any more is refused.
                let state = self.running.as_ref().map(|running| &running.home_state);
                let asked = state.zip(self.show.media().get(to));
                if let Some(why) = asked.and_then(|(state, item)| state.media_refusal(item)) {
                    return Err(why);
                }
                let kept = asked.is_some_and(|(state, item)| state.ndi.keeps_show_of(item));
                self.apply(vec![sp_engine::Command::ShowMedia(to)]);
                Ok(if kept {
                    Reply::with(crate::ndi_in::getting_ready_words(), json!({"ndi": "getting_ready"}))
                } else {
                    Reply::done(said)
                })
            }
            Change::Look { at, fit, looping } => {
                self.choose_media_look(at, fit, looping);
                let item = &self.show.media()[at];
                let video = crate::media::is_video(&item.path);
                let scaling = match item.fit {
                    _ if video && item.fit_by_shape && self.fits_before.contains(&item.id) => {
                        "filling the screen, or whole if a phone filmed it upright (its size isn't known yet)"
                    }
                    _ if video && item.fit_by_shape => {
                        "shown whole if it is taller than it is wide, else filling the screen (its size isn't known yet)"
                    }
                    ImageFit::Fit => "fitted inside the screen",
                    ImageFit::Fill => "filling the screen",
                    ImageFit::Stretch => "stretched to the screen",
                };
                if !video {
                    return Ok(Reply::done(format!("{}: {scaling}.", item.name)));
                }
                let loops = if looping { "looping" } else { "not looping" };
                Ok(Reply::done(format!("{}: {scaling}, {loops}.", item.name)))
            }
            Change::MoveInBin { at, slot, id, name } => {
                self.with_state(|state| state.media_request = Some(MediaRequest::Move(vec![at], slot)));
                self.handle_media_request();
                let names = self.media_names();
                let place = self.show.media().iter().position(|media| media.id == id).map_or(0, |at| at + 1);
                Ok(Reply::with(format!("{name} is now number {place} in the media bin."), json!(names)))
            }
            Change::DeleteFromBin { places, items, yes, used } => {
                let names: Vec<&str> = items.iter().map(|(_, name)| name.as_str()).collect();
                if !yes {
                    let name = match names.as_slice() {
                        [one] => (*one).to_owned(),
                        many => format!("{} items ({})", many.len(), many.join(", ")),
                    };
                    let used = used.map_or_else(String::new, |used| format!(" {used}"));
                    return Err(format!(
                        "Deleting {name} from the media bin can't be undone.{used} Add --yes to do it."
                    ));
                }
                // One sent from a page goes with its file (`media::UPLOADS`); any other file stays.
                let files: Vec<PathBuf> = places
                    .iter()
                    .filter_map(|at| self.show.media().get(*at))
                    .map(|item| item.path.clone())
                    .filter(|path| crate::media::uploads_folder().is_some_and(|dir| crate::media::is_sent(path, &dir)))
                    .filter(|path| std::fs::symlink_metadata(path).is_ok())
                    .collect();
                self.with_state(|state| state.media_request = Some(MediaRequest::Delete(places.clone())));
                self.handle_media_request();
                let gone = files.iter().filter(|path| std::fs::symlink_metadata(path).is_err()).count();
                let later = files.iter().filter(|path| self.deletes_later(path)).count();
                let mut reply = Reply::done(match names.as_slice() {
                    [one] if later > 0 => tf(
                        "remote.media.deleted_file_later",
                        "Deleted {name} from the media bin. Its file can\u{2019}t be deleted from this computer just now: SoftPresenter tries again for a minute.",
                        &[("name", one)],
                    ),
                    many if later > 0 => format!(
                        "Deleted {} items from the media bin: {}. Files of {later} of them, sent from a page, can\u{2019}t be deleted from this computer just now: SoftPresenter tries again for a minute.",
                        many.len(),
                        many.join(", ")
                    ),
                    [one] if gone > 0 => tf(
                        "remote.media.deleted_file",
                        "Deleted {name} from the media bin, and its file from this computer.",
                        &[("name", one)],
                    ),
                    many if gone > 0 => format!(
                        "Deleted {} items from the media bin: {}; and the files of those sent from a page, from this computer (any others stay where they are).",
                        many.len(),
                        many.join(", ")
                    ),
                    [one] => format!("Deleted {one} from the media bin (the file stays where it is)."),
                    many => format!(
                        "Deleted {} items from the media bin: {} (the files stay where they are).",
                        many.len(),
                        many.join(", ")
                    ),
                });
                for entry in removed_from_bin(&places, &items) {
                    reply.changed(entry);
                }
                Ok(reply)
            }
            Change::RenameTile { id, was, name } => {
                self.with_state(|state| state.media_request = Some(MediaRequest::Rename(id, name)));
                self.handle_media_request();
                let name = self
                    .show
                    .media()
                    .iter()
                    .find(|kept| kept.id == id)
                    .map(|kept| kept.name.clone())
                    .unwrap_or_default();
                let data = json!({ "item": name, "id": id.to_string() });
                if name == was {
                    return Ok(Reply::with(format!("The tile is called {name} already."), data));
                }
                Ok(Reply::with(format!("{was} is called {name} now."), data))
            }
            Change::Tile { request, said, data } => {
                self.with_state(|state| state.media_request = Some(request));
                self.handle_media_request();
                Ok(Reply::with(said, data))
            }
            Change::ClearBackdrop => {
                self.remove_backdrop();
                Ok(Reply::with(crate::backdrop::removed_words().to_owned(), json!({ "backdrop": null })))
            }
            Change::VideoLevel(level) => {
                self.with_state(|state| state.set_video_level(level));
                self.handle_video_level();
                Ok(Reply::with(format!("Every video's level is {level}."), json!({ "level": level })))
            }
            Change::Video { layer, request, said } => {
                // It may have ended, or begun, since it was planned: then it is so already.
                let playing = self.layer_video(layer).1.map(sp_video::Player::playing);
                if let Some(said) = done_already(request, playing) {
                    return Ok(Reply::done(said));
                }
                // Asked as the row's keys ask it, and carried out at once.
                self.with_state(|state| layer.ask(state, request));
                match layer {
                    RowVideo::Media => self.handle_video(),
                    RowVideo::Announcement => self.handle_announcement_video(),
                }
                // An end action (`end`, `loop`) is kept with the item: the reply says what will
                // happen.
                let said = match (request, layer) {
                    (VideoRequest::EndAction(end), RowVideo::Media) => self.video_end_said(end),
                    (VideoRequest::EndAction(end), RowVideo::Announcement) => {
                        crate::show_cli::announcement_end_said(end)
                    }
                    _ => said,
                };
                Ok(Reply::done(said))
            }
            Change::NdiMute { id, muted } => {
                self.mute_ndi_media(id, muted);
                Ok(Reply::done(format!("The NDI item's sound is {}.", if muted { "off" } else { "on" })))
            }
        }
    }

    /// A media command's words carried out by plan and apply at once: for its handler, which is
    /// sent words that are no row (`audio stop now`), so they answer as a row's do. `None` for
    /// words whose handler isn't on plan and apply.
    pub(crate) fn media_now(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let planned = plan_words(&Seen::of(self), args)?;
        Some(planned.and_then(|planned| self.media_carry_out(planned.change)))
    }
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let word = parsed.words.first().map(|word| word.to_lowercase()).unwrap_or_default();
    match plan_words(&Seen::of(app), &parsed.words) {
        Some(Ok(planned)) => Ok(Plan { id: parsed.spec.id, step: Step::Media(planned) }),
        Some(Err(text)) => Err(Refusal::of(text, &word)),
        None => {
            Err(Refusal(Reply::failed(format!("{} isn't one of the media rows on plan and apply.", parsed.spec.id))))
        }
    }
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Media(planned) = plan.step else {
        return Err(Refusal(Reply::failed(format!("{} isn't one of the media rows.", plan.id))));
    };
    if let Some(refused) = planned.against.moved(&Seen::of(app)) {
        return Err(refused);
    }
    // The command's first word, which its usage line starts with.
    let word = plan.id.split('.').next().unwrap_or_default();
    app.media_carry_out(planned.change).map_err(|text| Refusal::of(text, word))
}

/// The reply of `media-playlist stop` when it ended nothing on the Announcements layer: whether one
/// went round `behind` the words, and the media playlist still `up` on the layer, by name, with
/// whether another stop ends it there.
fn stopped_words(behind: bool, up: Option<(&str, bool)>) -> String {
    let Some((name, stops)) = up else {
        return if behind { "Stopped the media playlist." } else { "No media playlist was playing." }.to_owned();
    };
    let done = match behind {
        true => "Stopped the media playlist behind the words.",
        false => "No media playlist was playing behind the words.",
    };
    let ends = if stops { "media-playlist stop" } else { "announce stop" };
    format!("{done} {name} still plays on the Announcements layer: {ends} ends it.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(typed: &[&str]) -> Vec<String> {
        typed.iter().map(|word| (*word).to_owned()).collect()
    }

    /// `media-playlist stop` never says it stopped what wasn't playing, nor that all is quiet while
    /// one goes on over the slides.
    #[test]
    fn stop_says_what_it_stopped_and_what_plays_on() {
        assert_eq!(stopped_words(true, None), "Stopped the media playlist.");
        assert_eq!(stopped_words(false, None), "No media playlist was playing.");
        assert_eq!(
            stopped_words(true, Some(("Loop", true))),
            "Stopped the media playlist behind the words. Loop still plays on the Announcements layer: media-playlist stop ends it."
        );
        assert_eq!(
            stopped_words(false, Some(("Loop", false))),
            "No media playlist was playing behind the words. Loop still plays on the Announcements layer: announce stop ends it."
        );
    }

    /// Next goes on from a picture still being read, not from the one that still shows.
    #[test]
    fn next_goes_on_from_a_picture_still_being_read() {
        let mut bench = Bench::new();
        bench.live = Some(2);
        let words = words(&["media", "next"]);
        let said = |seen: Seen<'_>| plan_words(&seen, &words).expect("a media row on plan and apply").unwrap().words;
        assert_eq!(said(bench.seen()), "Show Olive.png behind the words.");
        assert_eq!(said(Seen { waited: Some(0), ..bench.seen() }), "Show Sky.png behind the words.");
    }

    /// A window's state with an audio playlist of two tracks and one more playlist, a media
    /// playlist, and a bin of two pictures and an input tile.
    struct Bench {
        state: HomeState,
        bin: Vec<MediaItem>,
        live: Option<usize>,
        playing: Playing,
        here: Result<(), String>,
        /// The media layer's video, and its player: playing, where it is, how long it is.
        video: Option<(VideoLive, PlayerSeen)>,
        ndi: Option<Uuid>,
    }

    /// The bench's video's bin item.
    const VIDEO: Uuid = Uuid::from_u128(7);

    /// A 24-second video, paused 10 seconds in.
    fn paused_video(bench: &mut Bench) {
        let live = VideoLive {
            name: "Walk-in.mp4".to_owned(),
            position: 10.0,
            duration: Some(24.0),
            playing: false,
            looping: false,
            sound: true,
            muted: false,
            end_action: sp_model::VideoEnd::Stop,
            in_playlist: false,
            settings: sp_model::VideoSettings::default(),
            start_past: None,
        };
        bench.video = Some((live, (false, 10.0, Some(24.0))));
    }

    fn playing_video(bench: &mut Bench) {
        paused_video(bench);
        if let Some((live, player)) = bench.video.as_mut() {
            live.playing = true;
            player.0 = true;
        }
    }

    impl Bench {
        fn new() -> Bench {
            let mut state = HomeState::default();
            let mut audio = crate::audio::Playlist::new("Audio".to_owned());
            audio.tracks = vec![
                crate::audio::Track::of(PathBuf::from("/sounds/Prelude.wav")),
                crate::audio::Track::of(PathBuf::from("/sounds/Organ.wav")),
            ];
            state.audio.playlists = vec![audio, crate::audio::Playlist::new("Walk-in".to_owned())];
            state.audio.current = 0;
            state.audio_volume = 0.8;
            let mut bin = vec![
                MediaItem::new("Olive.png".to_owned(), PathBuf::from("/pictures/Olive.png")),
                MediaItem::new("Sky.png".to_owned(), PathBuf::from("/pictures/Sky.png")),
            ];
            let mut tile = MediaItem::new("Lectern".to_owned(), PathBuf::from("ndi://lectern"));
            tile.ndi = Some(sp_model::NdiMedia { source: Some("PC (Lectern)".to_owned()), ..Default::default() });
            bin.push(tile);
            let mut loop_list = crate::media::Playlist::new("Loop".to_owned());
            loop_list.toggle(&bin[0].path);
            state.media_playlists = vec![loop_list];
            Bench { state, bin, live: None, playing: Playing::default(), here: Ok(()), video: None, ndi: None }
        }

        fn seen(&self) -> Seen<'_> {
            Seen {
                state: Some(&self.state),
                show: None,
                themes: &[],
                bin: &self.bin,
                live: self.live,
                waited: None,
                playing: self.playing,
                here: self.here.clone(),
                videos: Videos {
                    media: self.video.as_ref().map_or_else(LayerVideo::default, |(live, player)| LayerVideo {
                        id: Some(VIDEO),
                        live: Some(live),
                        player: Some(*player),
                    }),
                    announced: LayerVideo::default(),
                    row: self.video.as_ref().map(|_| RowVideo::Media),
                    ndi: self.ndi,
                },
            }
        }

        fn plan(&self, typed: &[&str]) -> Result<Planned, String> {
            plan_words(&self.seen(), &words(typed)).expect("a media row on plan and apply")
        }

        /// What a plan could change, to see it changed nothing.
        fn kept(&self) -> String {
            format!(
                "{:?} {:?} {:?} {:?} {}",
                self.state.audio, self.state.media_playlists, self.bin, self.live, self.state.audio_volume
            )
        }

        /// A plan's change to the window's state carried out here, as `media_carry_out` makes it
        /// for these changes: its reply's words.
        fn carry_out(&mut self, change: Change) -> String {
            match change {
                Change::Library { library, said } => {
                    self.state.audio = *library;
                    said
                }
                Change::MediaPlaylist { at, playlist, said, .. } => {
                    self.state.media_playlists[at] = *playlist;
                    said
                }
                Change::Player { said, .. } | Change::Same { said, .. } | Change::StepBin { said, .. } => said,
                other => panic!("not carried out on the bench: {other:?}"),
            }
        }
    }

    /// `media next` and `previous` pass over what can't be shown now, and are refused, as `media
    /// show` is, when nothing else in the bin can be: never "Showing" a thing the screens don't.
    #[test]
    fn a_step_through_the_bin_passes_over_what_cannot_be_shown() {
        let mut bench = Bench::new();
        // (A picture in place of the bench's NDI source, which no file is read for.)
        bench.bin[2] = MediaItem::new("Ivy.png".to_owned(), PathBuf::from("/pictures/Ivy.png"));
        let item = |bench: &Bench, step: &str| {
            bench.plan(&["media", step]).map(|planned| planned.data()["item"]["number"].as_u64())
        };
        bench.live = Some(0);
        bench.state.files.no_picture(&bench.bin[1].path, crate::media::Unavailable::Missing);
        assert_eq!(item(&bench, "next"), Ok(Some(3)), "past the second, which is missing");
        bench.live = Some(2);
        assert_eq!(item(&bench, "previous"), Ok(Some(1)));
        // Only the one up can be shown: refused, in the words for the next one.
        bench.live = Some(0);
        bench.state.files.no_picture(&bench.bin[2].path, crate::media::Unavailable::Unreadable);
        assert_eq!(item(&bench, "next"), Err(crate::media::Unavailable::Missing.refusal("Sky.png")));
        assert_eq!(item(&bench, "previous"), Err(crate::media::Unavailable::Unreadable.refusal("Ivy.png")));
        // Nothing up: the first that can be shown.
        bench.live = None;
        assert_eq!(item(&bench, "next"), Ok(Some(1)));
        bench.state.files.has_picture(&bench.bin[1].path);
        bench.state.files.no_picture(&bench.bin[0].path, crate::media::Unavailable::Missing);
        assert_eq!(item(&bench, "next"), Ok(Some(2)));
        // One item, up already: shown again, as before.
        bench.bin.truncate(1);
        bench.state.files = crate::file_facts::FileFacts::default();
        bench.live = Some(0);
        assert_eq!(item(&bench, "next"), Ok(Some(1)));
    }

    /// Each row's plan changes nothing and says what it would do; carried out, it changes just
    /// that and answers in the words its handler always did.
    #[test]
    fn a_media_plan_changes_nothing_and_carried_out_does_what_it_said() {
        let cases: &[(&[&str], &str, &str)] = &[
            (
                &["audio", "shuffle", "on"],
                "Play the tracks in a random order.",
                "Tracks play in a random order, each once before any plays again.",
            ),
            (&["audio", "through", "off"], "Turn Play through off in the Audio tab.", "Each track stops at its end."),
            (
                &["audio", "loop", "on"],
                "Turn Loop on in the Audio tab.",
                "The track playing plays again at its end (Play through is off, so it doesn't go on to the next).",
            ),
            (
                &["audio", "crossfade", "2s"],
                "Fade each track into the next over 2 s.",
                "The next track fades in over the last 2 s of the one before.",
            ),
            (
                &["audio", "playlist", "use", "Walk-in"],
                "Show the audio playlist Walk-in in the Audio tab, where Add puts tracks.",
                "The Audio tab shows Walk-in; Add puts tracks there.",
            ),
            (
                &["audio", "playlist", "rename", "Walk-in", "to", "Gathering"],
                "Rename the audio playlist Walk-in to Gathering.",
                "Renamed the audio playlist Walk-in to Gathering.",
            ),
            (
                &["audio", "track", "move", "Prelude", "to", "2"],
                "Move Prelude to place 2 in Audio.",
                "Moved Prelude to place 2 in Audio.",
            ),
            (
                &["audio", "track", "rename", "Organ", "to", "Organ in G"],
                "Rename Organ to Organ in G in Audio.",
                "Renamed Organ to Organ in G in Audio.",
            ),
            (
                &["audio", "track", "remove", "Organ"],
                "Take Organ out of Audio; its sound file stays.",
                "Took Organ out of Audio; the sound file stays.",
            ),
            (&["audio", "volume", "80"], "Set the audio's volume to 80.", "Volume 80."),
            (&["audio", "mute", "on"], "Mute the audio.", "Muted the audio."),
            (&["audio", "mute", "off"], "Change nothing: it is so already.", "The audio isn't muted."),
            (&["audio", "stop"], "Stop the audio.", "Stopped the audio."),
            (
                &["media-playlist", "add", "Sky.png", "Olive.png", "Sky.png", "to", "Loop"],
                "Add to the media playlist Loop: Sky.png.",
                "Added to Loop: Sky.png.",
            ),
            (
                &["media-playlist", "remove", "Olive.png", "from", "Loop"],
                "Take out of the media playlist Loop: Olive.png.",
                "Took out of Loop: Olive.png.",
            ),
            (
                &["media-playlist", "off", "Olive.png", "in", "Loop"],
                "Switch off in the media playlist Loop: Olive.png.",
                "Off in Loop (passed over when it plays): Olive.png.",
            ),
            (
                &["media-playlist", "seconds", "Loop", "10"],
                "Have the media playlist Loop show each picture for 10 seconds.",
                "Loop shows each picture for 10 seconds.",
            ),
            (
                &["media-playlist", "item-seconds", "Olive.png", "in", "Loop", "5"],
                "In the media playlist Loop, show for 5 seconds: Olive.png.",
                "In Loop, shown for 5 seconds: Olive.png.",
            ),
            (
                &["media-playlist", "announce", "Loop", "on"],
                "Have the media playlist Loop always play on the Announcements layer.",
                "Loop always plays on the Announcements layer.",
            ),
            (
                &["media-playlist", "follow", "Loop", "off"],
                "Have the media playlist Loop follow no folder.",
                "Loop no longer follows a folder.",
            ),
            (&["media", "next"], "Show Olive.png behind the words.", "Showing Olive.png behind the words."),
            (&["media", "back"], "Show Olive.png behind the words.", "Showing Olive.png behind the words."),
        ];
        for (typed, plan_words, said) in cases {
            let mut bench = Bench::new();
            let before = bench.kept();
            let planned = bench.plan(typed).unwrap_or_else(|problem| panic!("{typed:?}: {problem}"));
            assert_eq!(bench.kept(), before, "{typed:?}: the plan changed nothing");
            assert_eq!(planned.words(), *plan_words, "{typed:?}");
            assert!(planned.data()["does"].is_string(), "{typed:?}: {}", planned.data());
            assert!(planned.against.moved(&bench.seen()).is_none(), "{typed:?}: found against what is there");
            assert_eq!(bench.carry_out(planned.change), *said, "{typed:?}");
        }
        // Carried out, the library and the media playlist are as the plan found them to be.
        let mut bench = Bench::new();
        let planned = bench.plan(&["audio", "track", "move", "Prelude", "to", "2"]).expect("planned");
        bench.carry_out(planned.change);
        let names: Vec<&str> = bench.state.audio.shown().tracks.iter().map(|track| track.name.as_str()).collect();
        assert_eq!(names, ["Organ", "Prelude"]);
        let mut bench = Bench::new();
        let planned = bench.plan(&["media-playlist", "add", "Sky.png", "to", "Loop"]).expect("planned");
        bench.carry_out(planned.change);
        assert!(bench.state.media_playlists[0].has(&PathBuf::from("/pictures/Sky.png")));
    }

    /// A refused plan is its command's own refusal, word for word.
    #[test]
    fn a_refused_media_plan_is_the_commands_own_refusal() {
        let cases: &[(&[&str], &str)] = &[
            (&["audio", "shuffle", "maybe"], "audio shuffle on|off"),
            (&["audio", "crossfade", "13"], "audio crossfade SECONDS   (0 to 12)"),
            (&["audio", "pause", "on", "off"], "audio pause [on|off]"),
            (&["audio", "pause", "on"], "No track is playing or paused."),
            (&["audio", "seek", "10"], "No track is playing or paused."),
            (&["audio", "volume", "101"], "The volume goes from 0 to 100, not 101."),
            (&["audio", "volume", "x"], "audio volume 0-100"),
            (&["audio", "mute"], "audio mute on|off"),
            (&["audio", "playlist", "new", "audio"], "There is an audio playlist called audio already."),
            (
                &["audio", "playlist", "rename", "Walk-in", "to", "Audio"],
                "There is an audio playlist called Audio already.",
            ),
            (&["audio", "track", "move", "Prelude", "to", "3"], "Audio has 2 tracks; a track can go at 1 to 2."),
            (
                &["audio", "track", "move", "Prelude"],
                "audio track move TRACK to N | audio track rename TRACK to NAME | audio track remove TRACK",
            ),
            (&["media-playlist", "new", "loop"], "There is a media playlist called loop already."),
            (&["media-playlist", "add", "Olive.png", "to", "Loop"], "Nothing changed: in Loop already."),
            (&["media-playlist", "off", "Sky.png", "in", "Loop"], "Sky.png isn't in the media playlist Loop."),
            (
                &["media-playlist", "seconds", "Loop", "0"],
                "An item's time is a whole number of seconds from 1 to 3600, or usual, not 0.",
            ),
            (&["media-playlist", "follow", "Loop", "/no/such/folder"], "There is no folder /no/such/folder."),
            (&["media", "set", "Olive.png", "loop=on"], "Olive.png is a picture: loop is for videos."),
            (&["media", "set", "Olive.png", "zoom=2"], "zoom isn't a media setting: scaling, loop."),
            (&["media", "move", "Olive.png", "earlier"], "Olive.png is already first."),
            (&["media", "move", "Lectern", "later"], "Lectern is already last."),
            (&["media", "move", "Olive.png", "to", "9"], "The media bin has 3 items; there is no place 9."),
            (
                &["media", "input", "rename", "Olive.png", "to", "X"],
                "Olive.png isn\u{2019}t a video input: media input works on the bin\u{2019}s input tiles.",
            ),
            (&["video", "level", "101"], "video level [0-100]"),
            (
                &["video", "level", "80", "--layer", "media"],
                "The level is every video's, on either layer: video level [0-100], without --layer.",
            ),
        ];
        for (typed, refused) in cases {
            let bench = Bench::new();
            match bench.plan(typed) {
                Err(problem) => assert_eq!(problem, *refused, "{typed:?}"),
                Ok(planned) => panic!("{typed:?} was planned: {}", planned.words()),
            }
        }
        // Following a folder is refused to a page or an assistant before the folder is looked at.
        let mut bench = Bench::new();
        bench.here = Err("That is done at the computer, never by an AI assistant.".to_owned());
        let refused = bench.plan(&["media-playlist", "follow", "Loop", "/no/such/folder"]).expect_err("refused");
        assert_eq!(refused, "That is done at the computer, never by an AI assistant.");
        assert_eq!(
            bench.plan(&["media", "input", "mute", "Lectern"]).expect_err("refused"),
            crate::control::INPUT_USAGE
        );
        assert_eq!(bench.plan(&["media", "input", "rename"]).expect_err("refused"), crate::control::INPUT_USAGE);
        // Words whose handler isn't on plan and apply are left to it.
        for typed in [
            &["audio", "play", "Prelude"][..],
            &["media", "show", "Olive.png"],
            &["video", "level"],
            &["video", "status"],
        ] {
            assert!(plan_words(&bench.seen(), &words(typed)).is_none(), "{typed:?}");
        }
    }

    /// A delete without --yes is planned, and refused only as it is carried out, as a song's is;
    /// with it, the plan names what the real call does in `data.changed`.
    #[test]
    fn a_bin_delete_names_what_it_takes_out_only_with_its_yes() {
        let bench = Bench::new();
        let planned = bench.plan(&["media", "delete", "Sky.png"]).expect("planned");
        assert_eq!(planned.data()["yes"], false);
        assert!(planned.changed().is_empty());
        let planned = bench.plan(&["media", "delete", "2", "--yes"]).expect("planned");
        let id = bench.bin[1].id;
        assert_eq!(
            planned.changed(),
            [json!({ "kind": "media", "id": id, "name": "Sky.png", "was": 2, "removed": true })]
        );
        assert_eq!(planned.words(), "Delete from the media bin: Sky.png. The files stay where they are.");
        let planned = bench.plan(&["media-playlist", "delete", "Loop"]).expect("planned");
        assert_eq!(planned.data()["yes"], false);
    }

    /// A plan carried out once what it was found against has moved is refused (`changed`), and
    /// says what moved.
    #[test]
    fn a_media_plan_found_against_what_has_moved_since_is_refused() {
        let cases: &[(&[&str], &str)] = &[
            (&["audio", "shuffle", "on"], "audio"),
            (&["audio", "track", "remove", "Organ"], "audio"),
            (&["audio", "mute", "on"], "volume"),
            (&["media-playlist", "off", "Olive.png", "in", "Loop"], "media_playlists"),
            (&["media", "move", "Olive.png", "later"], "media"),
            (&["media", "next"], "media"),
        ];
        for (typed, part) in cases {
            let mut bench = Bench::new();
            let planned = bench.plan(typed).expect("planned");
            match *part {
                "audio" => bench.state.audio.playlists[0].tracks.reverse(),
                "volume" => bench.state.audio_volume = 0.5,
                "media_playlists" => bench.state.media_playlists[0].name = "Lobby".to_owned(),
                _ => bench.bin.swap(0, 1),
            }
            let refused = planned.against.moved(&bench.seen()).expect("refused");
            assert_eq!(refused.0.code.as_deref(), Some("changed"), "{typed:?}");
            assert_eq!(refused.0.data["moved"], json!([part]), "{typed:?}");
            assert!(refused.0.text.contains("changed since this was planned"), "{}", refused.0.text);
        }
        // The track playing, paused or played on since a pause was planned.
        let mut bench = Bench::new();
        bench.playing = Playing { track: Some(bench.state.audio.playlists[0].tracks[0].id), ..Playing::default() };
        let planned = bench.plan(&["audio", "pause", "on"]).expect("planned");
        assert_eq!(planned.words(), "Pause Prelude.");
        bench.playing.paused = true;
        assert!(planned.against.moved(&bench.seen()).is_some());
        // A switch flipped to what it is changes nothing, and is said so.
        let planned = bench.plan(&["audio", "pause", "on"]).expect("planned");
        assert_eq!(planned.words(), "Change nothing: it is so already.");
        assert_eq!(bench.carry_out(planned.change), "Prelude is paused already.");
    }

    /// The video rows plan what the row's keys would ask of the video, refuse as their handler
    /// did, and are refused once the video they were found against has changed.
    #[test]
    fn a_video_plan_asks_the_video_what_its_keys_ask_and_refuses_as_they_did() {
        let mut bench = Bench::new();
        assert_eq!(bench.plan(&["video", "play"]).expect_err("refused"), "No video is playing behind the words.");
        assert_eq!(
            bench.plan(&["video", "seek", "5", "--layer", "announcements"]).expect_err("refused"),
            "No video is playing on the Announcements layer."
        );
        // `--layer` before the word, and `video status`: their handler's.
        assert!(plan_words(&bench.seen(), &words(&["video", "--layer", "media", "play"])).is_none());
        assert!(plan_words(&bench.seen(), &words(&["video", "status"])).is_none());
        // With none behind the words but an input tile, `video mute` mutes the tile's sound.
        bench.ndi = Some(bench.bin[2].id);
        let tile = bench.plan(&["video", "mute", "on"]).expect("planned");
        assert_eq!(tile.words(), "Mute the NDI item's sound.");
        assert!(matches!(tile.change, Change::NdiMute { muted: true, .. }));
        assert_eq!(bench.plan(&["video", "mute", "maybe"]).expect_err("refused"), "Say on or off.");
        paused_video(&mut bench);
        let said = |planned: Planned| match planned.change {
            Change::Video { said, request, .. } => format!("{request:?}: {said}"),
            Change::Same { said, .. } => said,
            other => panic!("{other:?}"),
        };
        let cases: &[(&[&str], &str)] = &[
            (&["video", "pause"], "The video is paused already."),
            (&["video", "play"], "Playing(true): Playing the video."),
            (&["video", "restart"], "Restart: The video starts again."),
            (&["video", "seek", "30"], "The video is 24 seconds long."),
            (&["video", "seek", "-1"], crate::show_cli::VIDEO_USAGE),
            (&["video", "seek", "7"], "Seek(7.0): The video is at 7 seconds."),
            (&["video", "seek", "7.24"], "Seek(7.24): The video is at 7.2 seconds."),
            (&["video", "mute", "off"], "Muted(false): The video's sound is on."),
            (&["video", "loop", "off"], "EndAction(Stop): "),
            (&["video", "end", "clear"], "EndAction(Clear): "),
            (&["video", "end", "zzz"], crate::show_cli::VIDEO_USAGE),
            (&["video", "starts-at", "5"], "StartsAt(Some(5.0)): Starts at: 5.00 s."),
            (
                &["video", "starts-at", "24"],
                "The point must be inside the video and leave time between its start and end.",
            ),
            (&["video", "ends-at", "here"], "EndsAt(Some(10.0)): Ends at: 10.00 s."),
            (&["video", "ends-at", "reset"], "EndsAt(None): Ends at: reset."),
            (&["video", "ends-at", "x"], crate::show_cli::VIDEO_USAGE),
        ];
        let mut wrong = Vec::new();
        for (typed, expected) in cases {
            let got = bench.plan(typed).map_or_else(|refused| refused, said);
            if got != *expected {
                wrong.push(format!("{typed:?}: {got:?}"));
            }
        }
        assert!(wrong.is_empty(), "planned otherwise:\n{}", wrong.join("\n"));
        // Planned as the video plays, carried out just after it ended (or the other way round):
        // never refused for that, and never turned round into the other.
        let now = |bench: &Bench| bench.video.as_ref().map(|(_, player)| player.0);
        let play = bench.plan(&["video", "play"]).expect("planned");
        let seek = bench.plan(&["video", "seek", "7"]).expect("planned");
        playing_video(&mut bench);
        let pause = bench.plan(&["video", "pause"]).expect("planned");
        let request = |planned: &Planned| match &planned.change {
            Change::Video { request, .. } => *request,
            other => panic!("{other:?}"),
        };
        assert_eq!(request(&pause), VideoRequest::Playing(false));
        assert_eq!(done_already(request(&pause), now(&bench)), None, "still playing: paused");
        assert_eq!(done_already(request(&play), now(&bench)), Some("The video is playing already."));
        assert!(play.against.moved(&bench.seen()).is_none(), "it plays now: not refused");
        paused_video(&mut bench);
        assert_eq!(done_already(request(&pause), now(&bench)), Some("The video is paused already."), "it ended");
        assert!(pause.against.moved(&bench.seen()).is_none(), "it ended: not refused");
        assert_eq!(done_already(request(&play), now(&bench)), None, "still paused: played");
        assert!(seek.against.moved(&bench.seen()).is_none());
        assert_eq!(done_already(request(&seek), now(&bench)), None);
        // The video gone, or another up: refused.
        bench.video = None;
        for planned in [play, pause, seek] {
            let moved = planned.against.moved(&bench.seen()).expect("refused");
            assert_eq!(moved.0.data["moved"], json!(["video"]));
        }
    }

    /// Every media row on plan and apply, by its id, planned on the bench: what it would do, in
    /// words, and nothing changed. The ids are the catalog's media rows on plan and apply.
    #[test]
    fn every_media_row_on_plan_and_apply_is_planned_by_its_id() {
        fn playing(bench: &mut Bench) {
            let id = bench.state.audio.playlists[0].tracks[0].id;
            bench.playing = Playing { track: Some(id), ..Playing::default() };
            let length = Some(std::time::Duration::from_secs(60));
            bench.state.audio_playing = Playing { track: Some(id), length, ..Playing::default() };
        }
        fn olive_off(bench: &mut Bench) {
            let path = bench.bin[0].path.clone();
            bench.state.media_playlists[0].set_off(&path, true);
        }
        type Rows<'a> = &'a [(&'a str, &'a [&'a str], Option<fn(&mut Bench)>, &'a str)];
        let rows: Rows = &[
            ("audio.pause", &["audio", "pause"], None, "Pause the audio, or play it on if it is paused."),
            ("audio.pause-set", &["audio", "pause", "on"], Some(playing), "Pause Prelude."),
            ("audio.stop", &["audio", "stop"], None, "Stop the audio."),
            ("audio.volume", &["audio", "volume", "70"], None, "Set the audio's volume to 70."),
            ("audio.mute", &["audio", "mute", "on"], None, "Mute the audio."),
            ("audio.shuffle", &["audio", "shuffle", "off"], None, "Play the tracks in order."),
            ("audio.through", &["audio", "through", "on"], None, "Turn Play through on in the Audio tab."),
            (
                "audio.crossfade",
                &["audio", "crossfade", "0"],
                None,
                "Fade no track into the next: each starts as the one before ends.",
            ),
            ("audio.loop", &["audio", "loop", "off"], None, "Turn Loop off in the Audio tab."),
            ("audio.seek", &["audio", "seek", "10"], Some(playing), "Move Prelude to 0:10."),
            ("audio.playlist.new", &["audio", "playlist", "new", "Lobby"], None, "Make the audio playlist Lobby."),
            (
                "audio.playlist.delete",
                &["audio", "playlist", "delete", "Walk-in"],
                None,
                "Delete the audio playlist Walk-in; its sound files stay.",
            ),
            (
                "audio.playlist.use",
                &["audio", "playlist", "use", "2"],
                None,
                "Show the audio playlist Walk-in in the Audio tab, where Add puts tracks.",
            ),
            (
                "audio.playlist.rename",
                &["audio", "playlist", "rename", "Audio", "to", "Hymns"],
                None,
                "Rename the audio playlist Audio to Hymns.",
            ),
            (
                "audio.track.move",
                &["audio", "track", "move", "Organ", "to", "1"],
                None,
                "Move Organ to place 1 in Audio.",
            ),
            (
                "audio.track.rename",
                &["audio", "track", "rename", "Prelude", "to", "Opening"],
                None,
                "Rename Prelude to Opening in Audio.",
            ),
            (
                "audio.track.remove",
                &["audio", "track", "remove", "Prelude"],
                None,
                "Take Prelude out of Audio; its sound file stays.",
            ),
            ("media-playlist.new", &["media-playlist", "new", "Lobby"], None, "Make the media playlist Lobby."),
            (
                "media-playlist.add",
                &["media-playlist", "add", "Sky.png", "to", "Loop"],
                None,
                "Add to the media playlist Loop: Sky.png.",
            ),
            (
                "media-playlist.remove",
                &["media-playlist", "remove", "Olive.png", "from", "Loop"],
                None,
                "Take out of the media playlist Loop: Olive.png.",
            ),
            (
                "media-playlist.off",
                &["media-playlist", "off", "Olive.png", "in", "Loop"],
                None,
                "Switch off in the media playlist Loop: Olive.png.",
            ),
            (
                "media-playlist.on",
                &["media-playlist", "on", "Olive.png", "in", "Loop"],
                Some(olive_off),
                "Switch on again in the media playlist Loop: Olive.png.",
            ),
            (
                "media-playlist.seconds",
                &["media-playlist", "seconds", "Loop", "usual"],
                None,
                "Have the media playlist Loop show each picture for 8 seconds.",
            ),
            (
                "media-playlist.item-seconds",
                &["media-playlist", "item-seconds", "Olive.png", "in", "Loop", "usual"],
                None,
                "In the media playlist Loop, give back their usual time: Olive.png.",
            ),
            (
                "media-playlist.announce",
                &["media-playlist", "announce", "Loop", "off"],
                None,
                "Have the media playlist Loop no longer always play on the Announcements layer.",
            ),
            (
                "media-playlist.follow",
                &["media-playlist", "follow", "Loop", "/"],
                None,
                "Have the media playlist Loop follow the folder /.",
            ),
            (
                "media-playlist.follow-off",
                &["media-playlist", "follow", "Loop", "off"],
                None,
                "Have the media playlist Loop follow no folder.",
            ),
            (
                "media-playlist.delete",
                &["media-playlist", "delete", "Loop", "--yes"],
                None,
                "Delete the media playlist Loop; its pictures and videos stay in the bin.",
            ),
            ("media-playlist.stop", &["media-playlist", "stop"], None, "Stop the media playlist."),
            ("media.next", &["media", "next"], None, "Show Olive.png behind the words."),
            ("media.previous", &["media", "previous"], None, "Show Olive.png behind the words."),
            (
                "media.set",
                &["media", "set", "Sky.png", "scaling=stretch"],
                None,
                "Set how Sky.png fills the screen: scaling=stretch.",
            ),
            (
                "media.delete",
                &["media", "delete", "Sky.png", "--yes"],
                None,
                "Delete from the media bin: Sky.png. The files stay where they are.",
            ),
            (
                "media.move",
                &["media", "move", "Olive.png", "later"],
                None,
                "Move Olive.png to place 2 in the media bin.",
            ),
            (
                "media.move-to",
                &["media", "move", "Lectern", "to", "1"],
                None,
                "Move Lectern to place 1 in the media bin.",
            ),
            (
                "media.input.rename",
                &["media", "input", "rename", "Lectern", "to", "Pulpit"],
                None,
                "Rename Lectern to Pulpit.",
            ),
            ("media.input.mute", &["media", "input", "mute", "Lectern", "on"], None, "Mute Lectern's sound."),
            (
                "backdrop.clear",
                &["backdrop", "clear"],
                None,
                "Take the backdrop off: the screens are black when nothing is showing.",
            ),
            ("video.level-set", &["video", "level", "80"], None, "Set every video's level to 80."),
            ("video.play", &["video", "play"], Some(paused_video), "Play the video."),
            ("video.pause", &["video", "pause"], Some(playing_video), "Pause the video."),
            ("video.restart", &["video", "restart"], Some(paused_video), "Play the video from its start."),
            ("video.seek", &["video", "seek", "12.5"], Some(paused_video), "Move the video to 12.5 seconds."),
            ("video.loop", &["video", "loop", "on"], Some(paused_video), "At the video's end: loop."),
            ("video.mute", &["video", "mute", "on"], Some(paused_video), "Mute the video's sound."),
            ("video.end", &["video", "end", "next"], Some(paused_video), "At the video's end: next."),
            ("video.starts-at", &["video", "starts-at", "here"], Some(paused_video), "Start the video at 10.00 s."),
            ("video.ends-at", &["video", "ends-at", "20"], Some(paused_video), "End the video at 20.00 s."),
        ];
        let mut wrong = Vec::new();
        for (id, typed, set_up, said) in rows {
            let mut bench = Bench::new();
            if let Some(set_up) = set_up {
                set_up(&mut bench);
            }
            let found = super::super::resolve::resolve(&words(typed)).map(|parsed| parsed.spec.id);
            assert_eq!(found, Some(*id), "{typed:?} is the row {id}");
            let before = bench.kept();
            let planned = bench.plan(typed).unwrap_or_else(|problem| panic!("{id}: {problem}"));
            assert_eq!(bench.kept(), before, "{id}: the plan changed nothing");
            let does = planned.data()["does"].as_str().map(str::to_owned);
            if planned.words() != *said || does.is_none() {
                wrong.push(format!("{id}: {:?} {}", planned.words(), planned.data()));
            }
        }
        assert!(wrong.is_empty(), "planned otherwise:\n{}", wrong.join("\n"));
        let ids: std::collections::BTreeSet<&str> = rows.iter().map(|(id, ..)| *id).collect();
        let on_plan: std::collections::BTreeSet<&str> = super::super::catalog::CATALOG
            .iter()
            .filter(|spec| spec.area == super::super::catalog::Area::Media && spec.run.is_some())
            .map(|spec| spec.id)
            .collect();
        assert_eq!(ids, on_plan);
    }
}
