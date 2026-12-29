//! Command-line commands for running the show: opening a playlist item as a click does, jumping
//! to a group or a hot key, the continuous playlist, the video behind the words, stepping through
//! and setting media, the stage message and layouts, and test patterns. Each goes through the
//! window's own requests and says what it did.

use sp_engine::{Command, SlideRef};

use crate::control::Reply;
use crate::key_table::KeyAction;
use crate::studio::RowVideo;

/// Whether a name typed on the command line means this name: the same letters whatever their
/// case, in every alphabet (`припев` is `Припев`), ignoring spaces round either.
pub(crate) fn same_name(have: &str, typed: &str) -> bool {
    have.trim().to_lowercase() == typed.trim().to_lowercase()
}

pub(crate) fn on_off(word: Option<&String>) -> Result<bool, String> {
    match word.map(|w| w.to_lowercase()).as_deref() {
        Some("on" | "yes") => Ok(true),
        Some("off" | "no") => Ok(false),
        _ => Err("Say on or off.".to_owned()),
    }
}

/// The words of `playlist go`, after those two: the item, its slide, and the playlist it is in.
pub(crate) fn playlist_go_words(words: &[String]) -> Result<(String, Option<usize>, Option<String>), String> {
    let (head, list) = match words.iter().rposition(|w| w.eq_ignore_ascii_case("in")) {
        Some(at) if at + 1 < words.len() => (&words[..at], Some(words[at + 1..].join(" "))),
        _ => (words, None),
    };
    // A last word that is a number, after an item, is the slide.
    match head {
        [item @ .., last] if !item.is_empty() && last.parse::<usize>().is_ok() => {
            Ok((item.join(" "), last.parse::<usize>().ok(), list))
        }
        item if !item.is_empty() => Ok((item.join(" "), None, list)),
        _ => Err("playlist go ITEM [SLIDE] [in PLAYLIST]   (ITEM by number, title or uid)".to_owned()),
    }
}

/// The words of `group NAME [in SONG]`: the group's name or letter, and the song when one is named.
pub(crate) fn group_words(args: &[String]) -> Result<(String, Option<String>), String> {
    let words = args.get(1..).unwrap_or_default();
    let (name, song) = match words.iter().rposition(|w| w.eq_ignore_ascii_case("in")) {
        Some(at) if at + 1 < words.len() => (words[..at].join(" "), Some(words[at + 1..].join(" "))),
        _ => (words.join(" "), None),
    };
    if name.trim().is_empty() {
        return Err("group NAME [in SONG]   (or a group's letter: A for Verse 1, C for the chorus…)".to_owned());
    }
    Ok((name, song))
}

/// The `video` commands' usage line.
pub(crate) const VIDEO_USAGE: &str = "video status | play | pause | restart | seek SECONDS | loop on|off | mute on|off \
    | end stop|clear|loop|next | starts-at|ends-at here|SECONDS|reset   [--layer media|announcements] \
    | video level [0-100]";

/// A `video` command's words without `--layer media|announcements`, which comes after what the
/// video is to do, and the layer it names (`None` when it names none: the media layer's video).
pub(crate) fn video_layer(args: &[String]) -> Result<(Vec<String>, Option<RowVideo>), String> {
    let Some(at) = args.iter().position(|word| word.eq_ignore_ascii_case("--layer")) else {
        return Ok((args.to_vec(), None));
    };
    let layer = match args.get(at + 1).map(|word| word.to_lowercase()).as_deref() {
        Some("media") => RowVideo::Media,
        Some("announcements" | "announcement") => RowVideo::Announcement,
        _ => return Err("Which layer's video: --layer media or --layer announcements?".to_owned()),
    };
    if at < 2 {
        return Err("--layer comes after what the video is to do: video play --layer announcements".to_owned());
    }
    let mut rest = args.to_vec();
    rest.drain(at..at + 2);
    if rest.iter().any(|word| word.eq_ignore_ascii_case("--layer")) {
        return Err("Name one layer.".to_owned());
    }
    Ok((rest, Some(layer)))
}

/// What `sp` says a video on the Announcements layer will do at its end, once an end action has
/// been chosen: kept with the item, and there NEXT stops, as STOP does (`RowVideo::then`), so the
/// show behind the layer isn't moved by it.
pub(crate) fn announcement_end_said(end: sp_model::VideoEnd) -> String {
    let kept = format!("At the end: {}, kept with the item.", end.code());
    if RowVideo::Announcement.then(end) == end {
        kept
    } else {
        format!("{kept} On the Announcements layer it stops, as stop does.")
    }
}

/// The first slide that is on of the group a name typed on the command line means in this song: by
/// the group's name, else, for one letter, by the group that letter's key goes to (a group named in
/// the church's own language answers its English key, as with the key itself).
fn group_slide(song: &sp_model::Presentation, typed: &str) -> Option<usize> {
    let first = |is_it: &dyn Fn(&str) -> bool| {
        let mut before = 0;
        for group in &song.groups {
            if is_it(&group.name)
                && let Some(skip) = group.slides.iter().position(|slide| slide.enabled)
            {
                return Some(before + skip);
            }
            before += group.slides.len();
        }
        None
    };
    first(&|name| same_name(name, typed)).or_else(|| {
        let mut letters = typed.trim().chars();
        let names = letters.next().filter(|_| letters.next().is_none()).map(sp_model::groups_for_key)?;
        first(&|name| names.contains(&sp_model::group_name_in_english(name).as_str()))
    })
}

impl crate::App {
    /// `playlist go ITEM [SLIDE] [in PLAYLIST]`: opens an item as a click on it does (so the
    /// continuous playlist follows on from it), and with a slide number puts that slide on screen.
    pub(crate) fn playlist_go(&mut self, words: &[String]) -> Result<Reply, String> {
        let (item, slide, list) = playlist_go_words(words)?;
        let list = self.playlist_at_for_cli(list.as_deref())?;
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let at = crate::service_cli::item_in(&state.services.list[list], &item)?;
        let chosen = state.services.list[list].items[at].clone();
        let song = match &chosen {
            crate::service::Item::Song { key, .. } => Some(
                crate::studio::playlist_song(&self.show, state, key)
                    .ok_or_else(|| format!("{} can't be found.", chosen.title()))?,
            ),
            crate::service::Item::Header { name } => return Err(format!("{name} is a header; it opens nothing.")),
            crate::service::Item::Passage(_)
            | crate::service::Item::Media { .. }
            | crate::service::Item::MediaPlaylist { .. }
            | crate::service::Item::Placeholder { .. } => None,
        };
        // Never opened over something the operator has begun: a slide asked for still goes up.
        if let Some((why, refusal)) = self.item_kept_unopened(&chosen) {
            let Some(number) = slide else { return Err(refusal) };
            let shown = self.show_item_unopened((list, at), &chosen, song, number)?;
            return Ok(Reply::done(format!("{shown} {why}")));
        }
        // Refused before anything is opened.
        if let (Some(song), Some(number)) = (song, slide) {
            let presentation = self.show.presentations().get(song).ok_or("That song is gone.")?;
            if !(1..=presentation.slide_count()).contains(&number) {
                return Err(format!(
                    "{} has {} slides; there is no slide {number}.",
                    presentation.title,
                    presentation.slide_count()
                ));
            }
        }
        let (up, selected) = (self.show.live(), self.show.selected());
        let live = up.map(|at| at.presentation);
        self.with_state(|state| {
            state.services.show(list);
            state.open_the_item(at, song.or(Some(selected)), up);
            state.playlist_open = true;
            // As a click on it does, also when it is the open one already: Next goes by it.
            state.opened_here();
            if let crate::service::Item::Passage(saved) = &chosen {
                state.bible_open = true;
                state.bible.open_saved(saved, live, crate::home::SlidesOf::Passage);
            } else {
                state.bible_open = false;
            }
        });
        let Some(song) = song else {
            let title = chosen.title().to_owned();
            // A picture, video or media playlist of the announcements plays there, as a click on
            // its tile does.
            if slide == Some(1)
                && let Some((what, from)) = self.announced_item(at, &self.playlist_stops().0)
            {
                self.announce_clicked(what, from)?;
                return Ok(Reply::done(format!("Playing {title} on the Announcements layer.")));
            }
            // A picture, video or media playlist has one thing to show: 1 shows it (or plays it).
            return match (&chosen, slide) {
                (crate::service::Item::Passage(_), None) => {
                    Ok(Reply::done(format!("Opened {title} on the Bible page.")))
                }
                (crate::service::Item::Passage(_), Some(number)) => self.passage_go(&title, number),
                (crate::service::Item::Media { id, .. }, Some(1)) => {
                    let at = self
                        .show
                        .media()
                        .iter()
                        .position(|media| media.id == *id)
                        .ok_or_else(|| format!("{title} is no longer in the media bin."))?;
                    let state = self.running.as_ref().map(|running| &running.home_state);
                    let refused = state.and_then(|state| state.media_refusal(&self.show.media()[at]));
                    // `apply` leaves out what is refused, and says why in the window.
                    self.apply(vec![Command::ShowMedia(at)]);
                    refused.map_or_else(|| Ok(Reply::done(format!("Showing {title}."))), Err)
                }
                (crate::service::Item::MediaPlaylist { id, .. }, Some(1)) => {
                    let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                    if !state.media_playlists.iter().any(|playlist| playlist.id == *id) {
                        return Err(format!("The media playlist {title} has been deleted."));
                    }
                    self.play_media_playlist(*id)?;
                    Ok(Reply::done(format!("Playing the media playlist {title}, round and round.")))
                }
                (crate::service::Item::Placeholder { .. }, Some(_)) => Err(format!(
                    "{title} is a placeholder; it has nothing to show yet (sp playlist fill {title} with SONG)."
                )),
                (_, Some(_)) => Err(format!("{title} has one thing to show: say 1 to show it.")),
                (_, None) => Ok(Reply::done(format!("Opened {title}."))),
            };
        };
        let mut commands = vec![Command::Select(song)];
        if let Some(number) = slide {
            commands.push(Command::GoTo(SlideRef { presentation: song, slide: number - 1 }));
            // On screen from this item: of a song the playlist has twice, this copy.
            self.with_state(|state| state.show_from_item(Some(at)));
        }
        self.apply(commands);
        if slide.is_some() {
            return Ok(Reply::done(self.live_words()));
        }
        Ok(Reply::done(format!("Opened {}.", chosen.title())))
    }

    /// A slide of a playlist's item on screen for `playlist go`, the window staying on what it has
    /// open: of the playlist in front as `go --aim` shows it, the item then the one Next goes on
    /// from; of another, as `go SONG` shows a song. Returns what is said.
    fn show_item_unopened(
        &mut self,
        (list, at): (usize, usize),
        item: &crate::service::Item,
        song: Option<usize>,
        number: usize,
    ) -> Result<String, String> {
        use crate::service::Item;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let title = item.title().to_owned();
        if list == state.services.front_at() {
            return Ok(self.go_aimed(at, &[number.to_string()])?.text);
        }
        let (presentation, count) = match item {
            Item::Song { .. } => {
                let song = song.ok_or("That song is gone.")?;
                (song, self.show.presentations().get(song).map_or(0, |song| song.slide_count()))
            }
            Item::Passage(saved) => {
                let at = self
                    .show
                    .beside_songs(|show| crate::item_slide_for_a_command(show, state, saved, &title, number))?
                    .presentation;
                (at, self.show.presentations().get(at).map_or(0, |passage| passage.slide_count()))
            }
            Item::Media { .. } | Item::MediaPlaylist { .. } if number != 1 => {
                return Err(format!("{title} has one thing to show: say 1 to show it."));
            }
            Item::Media { id, .. } => {
                let media = self.show.media();
                let place = media.iter().position(|media| media.id == *id);
                let place = place.ok_or_else(|| format!("{title} is no longer in the media bin."))?;
                if let Some((what, from)) = crate::announcements::for_media(state, &media[place]) {
                    self.announce_clicked(what, from)?;
                    return Ok(format!("Playing {title} on the Announcements layer."));
                }
                let refused = state.media_refusal(&media[place]);
                // `apply` leaves out what is refused, and says why in the window.
                self.apply(vec![Command::ShowMedia(place)]);
                return refused.map_or_else(|| Ok(format!("Showing {title}.")), Err);
            }
            Item::MediaPlaylist { id, .. } => {
                if !state.media_playlists.iter().any(|playlist| playlist.id == *id) {
                    return Err(format!("The media playlist {title} has been deleted."));
                }
                if let Some((what, from)) = crate::announcements::for_media_playlist(state, *id) {
                    self.announce_clicked(what, from)?;
                    return Ok(format!("Playing {title} on the Announcements layer."));
                }
                self.play_media_playlist(*id)?;
                return Ok(format!("Playing the media playlist {title}, round and round."));
            }
            Item::Placeholder { .. } | Item::Header { .. } => return Err(format!("{title} has nothing to show.")),
        };
        if !(1..=count).contains(&number) {
            return Err(crate::control::no_such_slide(&title, count, &number.to_string()));
        }
        self.with_state(|state| {
            state.show_from_item(None);
            state.show_by_command(presentation);
        });
        self.apply(vec![Command::GoTo(SlideRef { presentation, slide: number - 1 })]);
        Ok(self.live_words())
    }

    /// A slide of the passage just opened on the Bible page, on screen, as a click on it there
    /// does. The passage takes its place among the show's at once, not when the window next
    /// draws.
    fn passage_go(&mut self, title: &str, number: usize) -> Result<Reply, String> {
        let running = self.running.as_mut().ok_or("The app isn't ready.")?;
        let Some((slot, passage)) = running.home_state.bible.pending.take() else {
            let message = running.home_state.bible.message.clone();
            return Err(message.unwrap_or_else(|| format!("Could not open {title}.")));
        };
        let (count, shown) = (passage.slide_count(), passage.title.clone());
        let asked = running.home_state.bible.asked_slides(slot);
        self.show.beside_songs(|show| crate::place_passage(show, &mut running.home_state.bible, slot, passage, asked));
        if !(1..=count).contains(&number) {
            return Err(format!("{shown} has {count} slides; there is no slide {number}."));
        }
        self.apply(vec![Command::Select(slot), Command::GoTo(SlideRef { presentation: slot, slide: number - 1 })]);
        Ok(Reply::done(format!("{shown}: {}", self.live_words())))
    }

    /// `group NAME|LETTER [in SONG]`: the first slide of a group on screen, in the song on
    /// screen (or the one shown, or the one named), as the group's letter key does.
    pub(crate) fn ctl_group(&mut self, args: &[String]) -> Result<Reply, String> {
        let (name, song) = group_words(args)?;
        let at = match song {
            Some(song) => self.find_song(&song)?,
            None => self.group_song(),
        };
        let found = self.group_slide(&name, at)?;
        // The window stays on the song and item it has open.
        self.with_state(|state| state.show_by_command(at));
        self.apply(vec![Command::GoTo(found)]);
        Ok(Reply::done(self.live_words()))
    }

    /// The song `group NAME` looks in when none is named: the one on screen; cleared, the one a
    /// command put up; else the one chosen.
    pub(crate) fn group_song(&self) -> usize {
        let theirs = self.running.as_ref().and_then(|r| r.home_state.put_up_by_command(&self.show));
        self.show.live().map(|at| at.presentation).or(theirs).unwrap_or(self.show.selected())
    }

    /// Why `playlist go` leaves this item unopened now ([`HomeState::keeps_item_unopened`]), and
    /// what it is refused with when no slide of it is asked for.
    ///
    /// [`HomeState::keeps_item_unopened`]: crate::home::HomeState::keeps_item_unopened
    pub(crate) fn item_kept_unopened(&self, item: &crate::service::Item) -> Option<(String, String)> {
        let state = &self.running.as_ref()?.home_state;
        if !state.keeps_item_unopened(item) {
            return None;
        }
        let why = crate::home::not_opened(self.remote_call, state.reference_in_the_way());
        // A passage waits for a Bible slide in the editor: said as `bible REFERENCE` says it.
        let passage = matches!(item, crate::service::Item::Passage(_));
        let refusal = state.passage_refused(self.remote_call).filter(|_| passage).unwrap_or_else(|| why.clone());
        Some((why, refusal))
    }

    /// The slide `group NAME` puts on screen from the song at `at`; nothing is changed.
    pub(crate) fn group_slide(&self, name: &str, at: usize) -> Result<SlideRef, String> {
        let presentation = self.show.presentations().get(at).ok_or("That song is gone.")?;
        // By the group's name, else by its letter.
        let found = group_slide(presentation, name).map(|slide| SlideRef { presentation: at, slide });
        let mut groups: Vec<&str> = Vec::new();
        for group in &presentation.groups {
            if !groups.contains(&group.name.as_str()) {
                groups.push(group.name.as_str());
            }
        }
        found.ok_or_else(|| {
            format!("{} has no group {}. Its groups: {}.", presentation.title, name.trim(), groups.join(", "))
        })
    }

    /// `hotkey KEY`: the slide with that hot key on screen, as pressing the key does.
    pub(crate) fn ctl_hotkey(&mut self, args: &[String]) -> Result<Reply, String> {
        let found = self.hotkey_slide(args)?;
        Ok(self.show_slide(found))
    }

    /// The slide `hotkey KEY` puts on screen, found as pressing the key finds it.
    pub(crate) fn hotkey_slide(&self, args: &[String]) -> Result<SlideRef, String> {
        let key = args.get(1).filter(|k| k.chars().count() == 1).ok_or("hotkey KEY   (one letter or digit)")?;
        let letter = key.chars().next().unwrap_or(' ').to_ascii_uppercase();
        self.show.hot_key_slide(letter).ok_or_else(|| format!("No slide of the song shown has the hot key {letter}."))
    }

    /// A slide of the song on screen (or shown) put on screen, as a hot key puts it: the reply
    /// says what is on screen after.
    pub(crate) fn show_slide(&mut self, at: SlideRef) -> Reply {
        self.apply(vec![Command::GoTo(at)]);
        Reply::done(self.live_words())
    }

    /// `continuous on|off`: whether the playlist goes on to its next item after a song's last slide.
    pub(crate) fn ctl_continuous(&mut self, args: &[String]) -> Result<Reply, String> {
        let on = on_off(args.get(1))?;
        Ok(self.set_continuous(on))
    }

    /// `continuous on|off` carried out, and its reply.
    pub(crate) fn set_continuous(&mut self, on: bool) -> Reply {
        self.with_state(|state| state.continuous = on);
        Reply::done(format!(
            "Continuous {}: {}.",
            if on { "on" } else { "off" },
            if on {
                "after a song's last slide, Next goes on to the playlist's next item"
            } else {
                "Next stops at a song's last slide"
            }
        ))
    }

    /// Query or control the video behind the words.
    pub(crate) fn ctl_video(&mut self, args: &[String]) -> Result<Reply, String> {
        // `video level N`, and what the preview block's row's keys ask of a video (play, pause,
        // restart, seek, loop, mute, end, starts-at, ends-at): by plan and apply
        // (`commands::media`). Which layer's video: the media layer's unless `--layer
        // announcements` says otherwise. The level is every video's.
        if let Some(done) = self.media_now(args) {
            return done;
        }
        let (args, layer) = video_layer(args)?;
        let args = &args[..];
        if args.get(1).is_some_and(|word| word.eq_ignore_ascii_case("level")) {
            return self.ctl_video_level(args);
        }
        let layer = layer.unwrap_or(RowVideo::Media);
        let none = match layer {
            RowVideo::Media => "No video is playing behind the words.",
            RowVideo::Announcement => "No video is playing on the Announcements layer.",
        };
        let (live, player) = self.layer_video(layer);
        if player.is_none() {
            return Err(none.to_owned());
        }
        if !args.get(1).is_some_and(|word| word.eq_ignore_ascii_case("status")) {
            return Err(VIDEO_USAGE.to_owned());
        }
        let live = live.ok_or(none)?;
        let level = self.running.as_ref().map_or(100, |r| r.home_state.video_level);
        let mut data = live.points_json(level);
        data["position"] = serde_json::json!(live.position);
        data["playing"] = serde_json::json!(live.playing);
        data["muted"] = serde_json::json!(live.muted);
        // Asked to play, and waiting for the sound's output (a Mac's display asleep).
        let waiting = player.is_some_and(sp_video::Player::waiting_for_output);
        data["waiting_for_sound_output"] = serde_json::json!(waiting);
        let (start, end) = live.bounds();
        let end = end.map_or_else(|| "unknown".to_owned(), |end| format!("{end:.2} s"));
        let action = if live.in_playlist { "" } else { live.end_action.code() };
        let mut text = format!("At the end: {action}\nStarts at: {start:.2} s\nEnds at: {end}");
        if waiting {
            text.push_str(
                "\nWaiting for the sound's output to start (a display or TV asleep?): the video plays, with \
                 its sound, once it does.",
            );
        }
        Ok(Reply::with(text, data))
    }

    /// The video a layer shows, as its handler finds it: what the window keeps of it, and its
    /// player. On the Announcements layer, the video of the item announced now
    /// (`handle_announcement_video`).
    pub(crate) fn layer_video(&self, layer: RowVideo) -> (Option<&crate::home::VideoLive>, Option<&sp_video::Player>) {
        let state = self.running.as_ref().map(|r| &r.home_state);
        match layer {
            RowVideo::Media => {
                (state.and_then(|s| s.video_live.as_ref()), self.video.as_ref().map(|(_, player)| player))
            }
            RowVideo::Announcement => {
                let on = self.announcing.as_ref();
                let item = on.and_then(|on| on.item);
                let live = state
                    .and_then(|s| s.announcement_media.as_ref())
                    .filter(|shown| Some(shown.item) == item)
                    .and_then(|shown| shown.video.as_ref());
                (live, on.and_then(|on| on.video.as_ref()))
            }
        }
    }

    /// `video level`: every video's level, on either layer, as VOLUME under the preview and
    /// Settings › Sound show it. Setting it (`video level N`) is carried out by plan and apply
    /// (`commands::media`): given to every video playing at once (a muted one stays silent), and
    /// kept with the settings.
    fn ctl_video_level(&mut self, args: &[String]) -> Result<Reply, String> {
        let usage = "video level [0-100]";
        match args {
            [_, _] => {
                let level = self.video_level();
                Ok(Reply::with(format!("Every video's level: {level}."), serde_json::json!({ "level": level })))
            }
            _ => Err(usage.to_owned()),
        }
    }

    /// `words hide|show`: the window's Hide the Words and Show Again, carried out as their keys
    /// are (`key_action`). Hiding takes the words off the slide on screen and keeps its background
    /// and media; Show Again puts hidden words back, or else the slide the last clear took off,
    /// while its place still holds it. The reply says what changed, read back from the show.
    pub(crate) fn ctl_words(&mut self, args: &[String]) -> Result<Reply, String> {
        let usage = "words hide | words show";
        let (live, hidden) = (self.show.live(), self.show.words_hidden());
        match (args.get(1).map(|word| word.to_lowercase()).as_deref(), args.len()) {
            (Some("hide"), 2) => {
                if live.is_none() {
                    return Err("Nothing is on screen: there are no words to hide.".to_owned());
                }
                if hidden {
                    return Ok(Reply::done(format!("The words are hidden already. {}", self.live_words())));
                }
                self.key_action(KeyAction::HideWords);
                if !self.show.words_hidden() {
                    return Err("The words could not be hidden.".to_owned());
                }
                Ok(Reply::done(format!("The words are hidden; the background and media stay. {}", self.live_words())))
            }
            (Some("show"), 2) => {
                self.key_action(KeyAction::ShowAgain);
                let now = self.show.live();
                if hidden && !self.show.words_hidden() {
                    Ok(Reply::done(format!("The words are back. {}", self.live_words())))
                } else if live.is_none() && now.is_some() {
                    Ok(Reply::done(format!("Shown again. {}", self.live_words())))
                } else if live.is_some() {
                    Ok(Reply::done(format!("The words are on screen already. {}", self.live_words())))
                } else {
                    Err("Nothing to show again: no slide was taken off that can come back.".to_owned())
                }
            }
            _ => Err(usage.to_owned()),
        }
    }

    /// What is picked to go on screen next (by Enter, or `show-picked`), for `pick` and `status`:
    /// its song or passage, the slide's number and how many it has, and what it is; `null` when
    /// nothing is (`HomeState::pick`).
    pub(crate) fn picked_json(&self) -> serde_json::Value {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return serde_json::Value::Null };
        let Some(at) = state.pick(&self.show) else { return serde_json::Value::Null };
        let song = self.show.presentations().get(at.presentation);
        serde_json::json!({
            "song": song.map(|song| song.title.clone()),
            "slide": at.slide + 1,
            "slides": song.map(|song| song.slide_count()),
            "kind": self.kind_of(at.presentation),
            "id": song.filter(|_| !self.app_made(at.presentation)).map(|song| song.id),
        })
    }

    /// What `pick SLIDE` picks a slide of: the song the window shows, or in the Bible view the
    /// passage it shows; and whether it is the Bible view's.
    pub(crate) fn pick_source(&self) -> Result<(usize, bool), String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        if state.view_request.is_none() && state.edit_kind().is_some() {
            return Err("The Edit view is open: slides are picked in the Service and Bible views.".to_owned());
        }
        let bible = state.bible_view_now();
        let presentation =
            if bible { state.bible.slots.map(|slots| slots[state.bible.showing]) } else { Some(self.show.selected()) };
        presentation
            .filter(|at| self.show.presentations().get(*at).is_some())
            .filter(|_| !bible || !state.bible.shown.is_empty())
            .map(|at| (at, bible))
            .ok_or_else(|| {
                if bible { "Look a passage up first." } else { "No song is shown in the window." }.to_owned()
            })
    }

    /// `pick`: the slide picked to go on screen next, as a click set to pick in Settings › Keys
    /// picks one; `pick SLIDE`: that slide of the song the window shows (in the Bible view, of
    /// the passage it shows) picked, nothing going on screen; `pick next|previous`: the pick
    /// moved, as → and ← move it while one is picked (`move_pick`). Enter, or `show-picked`,
    /// puts it on screen.
    pub(crate) fn ctl_pick(&mut self, args: &[String]) -> Result<Reply, String> {
        let usage = "pick | pick SLIDE | pick next|previous";
        let said = |app: &Self| {
            let picked = app.picked_json();
            let text = match (picked["song"].as_str(), picked["slide"].as_u64()) {
                (Some(song), Some(slide)) => format!(
                    "Picked: {song}, slide {slide} of {}. show-picked (or Enter) puts it on screen.",
                    picked["slides"]
                ),
                _ => "Nothing is picked.".to_owned(),
            };
            // What `pick SLIDE` would pick a slide of now, so a question can name it.
            let from = app.pick_source().ok().map(|(at, _)| {
                let song = &app.show.presentations()[at];
                serde_json::json!({
                    "song": song.title,
                    "slides": song.slide_count(),
                    "kind": app.kind_of(at),
                    "id": (!app.app_made(at)).then_some(song.id),
                })
            });
            Reply::with(text, serde_json::json!({ "picked": picked, "from": from }))
        };
        let word = args.get(1).map(|word| word.to_lowercase());
        match (word.as_deref(), args.len()) {
            (None, _) => Ok(said(self)),
            (Some(step @ ("next" | "previous" | "prev")), 2) => {
                let running = self.running.as_mut().ok_or("The app isn't ready.")?;
                let had = running.home_state.pick(&self.show).is_some();
                let moved = crate::move_pick(&self.show, &mut running.home_state, step == "next");
                match (moved, had) {
                    (Some(_), _) => Ok(said(self)),
                    (None, true) => {
                        let mut reply = said(self);
                        reply.text = format!(
                            "The pick is at the {} slide already. {}",
                            if step == "next" { "last" } else { "first" },
                            reply.text
                        );
                        reply.data["at_end"] = true.into();
                        Ok(reply)
                    }
                    (None, false) => Err("Nothing is picked to move: pick SLIDE first.".to_owned()),
                }
            }
            (Some(number), 2) if number.parse::<usize>().is_ok() => {
                let number = number.parse::<usize>().unwrap_or_default();
                let (presentation, bible) = self.pick_source()?;
                let song = &self.show.presentations()[presentation];
                let count = song.slide_count();
                if !(1..=count).contains(&number) {
                    return Err(crate::control::no_such_slide(&song.title, count, &number.to_string()));
                }
                let at = SlideRef { presentation, slide: number - 1 };
                if song.slide(at.slide).is_some_and(|(_, slide)| !slide.enabled) {
                    return Err(format!("Slide {number} of {} is switched off: it is never shown.", song.title));
                }
                if self.show.live() == Some(at) {
                    return Err(format!("Slide {number} of {} is on screen already.", song.title));
                }
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                state.set_pick(&self.show, at, bible);
                if state.pick(&self.show) != Some(at) {
                    state.picked = None;
                    return Err(format!("Slide {number} of {} can't be picked now.", song.title));
                }
                Ok(said(self))
            }
            _ => Err(usage.to_owned()),
        }
    }

    /// `show-picked`: what Enter puts on screen, carried out as the key is (`App::enter_does`):
    /// the slide picked; else, in the Service view, the open item of the playlist from its first
    /// slide (with a library listed, the song shown); in the Bible view nothing until a verse is
    /// picked.
    pub(crate) fn ctl_show_picked(&mut self, args: &[String]) -> Result<Reply, String> {
        if args.len() > 1 {
            return Err("show-picked".to_owned());
        }
        let bible = self.running.as_ref().is_some_and(|r| r.home_state.bible_view_now());
        match self.enter_does() {
            Some(crate::running::Do::Show(_)) if self.show.live().is_some() => Ok(Reply::done(self.live_words())),
            Some(crate::running::Do::Start { item, .. }) => {
                let title = self.playlist_stops().1.get(item).cloned().unwrap_or_default();
                let started = format!("Started item {}, {title}.", item + 1);
                Ok(Reply::done(match self.show.live() {
                    Some(_) => format!("{started} {}", self.live_words()),
                    None => started,
                }))
            }
            _ if bible => Err("No verse is picked: pick one first (pick VERSE).".to_owned()),
            _ => Err("Nothing is picked, and nothing is open to put on screen.".to_owned()),
        }
    }

    /// What `sp` says the video on the media layer will do at its end, once an end action has
    /// been chosen: what will happen. A media playlist decides while it plays the video (it
    /// loops only as the playlist's one item, as it is set); the choice is kept with the item
    /// for when it plays by itself.
    pub(crate) fn video_end_said(&self, end: sp_model::VideoEnd) -> String {
        use sp_model::VideoEnd;
        let looping =
            self.running.as_ref().and_then(|r| r.home_state.video_live.as_ref()).is_some_and(|live| live.looping);
        // As `loops_now` asks it: whether a media playlist plays the video, with others to go on to.
        let others = self.media_cycle.as_ref().map(|cycle| self.playlist_has_others(cycle.playlist, cycle.shown));
        let kept = format!("At the end: {}, kept for when the video plays by itself.", end.code());
        match others {
            Some(true) => format!("{kept} In the media playlist it plays to its end, then the playlist goes on."),
            Some(false) if looping => format!("{kept} In the media playlist, as its only item, it loops."),
            Some(false) => format!("{kept} In the media playlist, as its only item, it stops at its end."),
            None => match end {
                VideoEnd::Stop => "At the end: stop. The video stays on its last picture.".to_owned(),
                VideoEnd::Clear => "At the end: clear. The video is taken off.".to_owned(),
                VideoEnd::Loop => "At the end: loop. The video starts again.".to_owned(),
                VideoEnd::Next => "At the end: next. Next goes on, and the video is taken off.".to_owned(),
            },
        }
    }

    /// The stage commands beside `stage on|off`: the layouts and their objects read. The rest are
    /// carried out by plan and apply (`commands::stage`): only words that fit none of their rows
    /// come here.
    pub(crate) fn ctl_stage_more(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        Some(match args.get(1)?.to_lowercase().as_str() {
            "message" | "layout" | "picture" | "frame" => crate::commands::stage::without_a_row(self, args),
            "layouts" => self.stage_layouts(),
            "objects" => self.stage_objects(args.get(2..).unwrap_or_default()),
            _ => return None,
        })
    }

    /// A stage layout by its name or number, as `stage layouts` lists them.
    pub(crate) fn stage_layout_at(&self, typed: &str) -> Result<usize, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        crate::stage_editor::layout_named(state, typed)
    }

    /// `stage objects LAYOUT`: a stage layout's objects, back first as they are drawn: what each
    /// shows, and where.
    fn stage_objects(&self, words: &[String]) -> Result<Reply, String> {
        let at = self.stage_layout_at(&words.join(" ")).map_err(|p| format!("stage objects LAYOUT: {p}"))?;
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let layout = &state.stage_layouts[at];
        let objects = crate::stage::objects(layout);
        let mut lines = Vec::new();
        let mut data = Vec::new();
        for (number, object) in objects.iter().enumerate() {
            let shows = crate::stage::describe(object, &state.screens);
            let place = object.frame.unwrap_or(sp_model::SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 });
            let marks = match (object.hidden, object.locked) {
                (true, true) => " (hidden, locked)",
                (true, false) => " (hidden)",
                (false, true) => " (locked)",
                (false, false) => "",
            };
            lines.push(format!(
                "{}. {}: {shows}, at x={:.0} y={:.0} w={:.0} h={:.0}{marks}",
                number + 1,
                object.name,
                place.x,
                place.y,
                place.w,
                place.h
            ));
            let screen = match &object.kind {
                sp_model::ObjectKind::Screen { screen, .. } => {
                    let (shown, fell_back) = crate::stage::source_screen(*screen, &state.screens);
                    let name = |id: Option<sp_model::Uuid>| {
                        state.screens.iter().find(|s| Some(s.id) == id).map(|s| s.name.clone())
                    };
                    serde_json::json!({"chosen": screen.map_or("main".to_owned(), |_| name(*screen).unwrap_or_default()),
                        "shows": name(shown), "fell_back": fell_back})
                }
                _ => serde_json::Value::Null,
            };
            data.push(serde_json::json!({
                "object": number + 1,
                "id": object.id.to_string(),
                "name": object.name,
                "kind": crate::commands::objects::kind_word(object),
                "shows": shows,
                "item": crate::stage::item_of(object),
                "screen": screen,
                "frame": {"x": place.x, "y": place.y, "w": place.w, "h": place.h},
                "hidden": object.hidden,
                "locked": object.locked,
            }));
        }
        let text = format!("{}, back first:\n{}", layout.name, lines.join("\n"));
        Ok(Reply::with(text, serde_json::json!(data)))
    }

    /// `stage layouts`: each stage layout, and the screens that show it.
    fn stage_layouts(&self) -> Result<Reply, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let lines: Vec<String> = state
            .stage_layouts
            .iter()
            .map(|layout| {
                let on: Vec<&str> = state
                    .screens
                    .iter()
                    .filter(|s| s.stage_layout == Some(layout.id))
                    .map(|s| s.name.as_str())
                    .collect();
                if on.is_empty() { layout.name.clone() } else { format!("{} (on {})", layout.name, on.join(", ")) }
            })
            .collect();
        let data: Vec<serde_json::Value> = state
            .stage_layouts
            .iter()
            .map(|layout| {
                let on: Vec<&str> = state
                    .screens
                    .iter()
                    .filter(|s| s.stage_layout == Some(layout.id))
                    .map(|s| s.name.as_str())
                    .collect();
                serde_json::json!({
                    "name": layout.name,
                    "screens": on,
                    "id": layout.id,
                    "rev": crate::control::revs::rev_of(layout),
                })
            })
            .collect();
        Ok(Reply::with(crate::control::numbered(&lines), serde_json::json!(data)))
    }

    /// `test …` or `identify …` in words their rows don't take (`test zzz`), refused with how
    /// they are used; read and carried out as their rows are (`commands::screens`).
    pub(crate) fn ctl_test(&mut self, args: &[String]) -> Result<Reply, String> {
        let planned =
            crate::commands::screens::read_live(args, |name| crate::commands::screens::screen_named(self, name))?;
        Ok(crate::commands::screens::carry_out(self, planned).unwrap_or_else(|refused| refused.0))
    }
}

#[cfg(test)]
mod tests {
    use super::{RowVideo, announcement_end_said, group_slide, same_name, video_layer};

    #[test]
    fn names_match_in_any_case_in_any_alphabet() {
        assert!(same_name("Припев", "припев"));
        assert!(same_name("припев", " ПРИПЕВ "));
        assert!(same_name("Verse 1", "verse 1"));
        assert!(same_name("Strophe Ä", "strophe ä"));
        assert!(!same_name("Припев", "Куплет"));
        assert!(!same_name("Припев 1", "Припев"));
    }

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    /// `--layer` names the layer after what the video is to do, and comes out of the words the
    /// rest is read from; none is the media layer's.
    #[test]
    fn a_video_commands_layer_comes_after_what_it_does() {
        assert_eq!(video_layer(&words("video play")), Ok((words("video play"), None)));
        assert_eq!(
            video_layer(&words("video pause --layer announcements")),
            Ok((words("video pause"), Some(RowVideo::Announcement)))
        );
        assert_eq!(
            video_layer(&words("video seek 30 --LAYER Media")),
            Ok((words("video seek 30"), Some(RowVideo::Media)))
        );
        assert_eq!(
            video_layer(&words("video seek --layer announcement 30")),
            Ok((words("video seek 30"), Some(RowVideo::Announcement)))
        );
        for line in [
            "video --layer announcements play",
            "video play --layer",
            "video play --layer stage",
            "video play --layer media --layer announcements",
        ] {
            assert!(video_layer(&words(line)).is_err(), "{line}");
        }
    }

    /// On the Announcements layer NEXT stops, as STOP does, and the reply says so.
    #[test]
    fn an_announcement_videos_end_is_said_as_it_will_be() {
        use sp_model::VideoEnd;
        assert_eq!(announcement_end_said(VideoEnd::Loop), "At the end: loop, kept with the item.");
        assert!(announcement_end_said(VideoEnd::Next).ends_with("it stops, as stop does."));
    }

    #[test]
    fn a_group_is_found_by_its_name_or_its_key_in_the_song_asked_for() {
        let mut song =
            sp_model::parse_song_text("Song", "[Verse 1]\nOne\n\nOne more\n\n[Припев]\nTwo\n\n[Verse 2]\nThree\n");
        for (typed, slide) in
            [("verse 1", Some(0)), ("ПРИПЕВ", Some(2)), ("c", Some(2)), (" C ", Some(2)), ("verse 2", Some(3))]
        {
            assert_eq!(group_slide(&song, typed), slide, "{typed}");
        }
        for typed in ["bridge", "zz", "", "ab"] {
            assert_eq!(group_slide(&song, typed), None, "{typed}");
        }
        // Its first slide that is on.
        song.groups[0].slides[0].enabled = false;
        assert_eq!(group_slide(&song, "Verse 1"), Some(1));
        song.groups[1].slides[0].enabled = false;
        assert_eq!(group_slide(&song, "c"), None);
    }
}
