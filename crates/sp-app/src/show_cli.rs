//! Command-line commands for running the show: opening a playlist item as a click does, jumping
//! to a group or a hot key, the continuous playlist, the video behind the words, stepping through
//! and setting media, the stage message and layouts, and test patterns. Each goes through the
//! window's own requests and says what it did.

use sp_engine::{Command, SlideRef};

use crate::commands::ids::find as find_by_id;
use crate::control::Reply;
use crate::home::VideoRequest;
use crate::key_table::KeyAction;
use crate::studio::RowVideo;

/// Whether a name typed on the command line means this name: the same letters whatever their
/// case, in every alphabet (`припев` is `Припев`), ignoring spaces round either.
pub(crate) fn same_name(have: &str, typed: &str) -> bool {
    have.trim().to_lowercase() == typed.trim().to_lowercase()
}

fn on_off(word: Option<&String>) -> Result<bool, String> {
    match word.map(|w| w.to_lowercase()).as_deref() {
        Some("on" | "yes") => Ok(true),
        Some("off" | "no") => Ok(false),
        _ => Err("Say on or off.".to_owned()),
    }
}

/// A `video` command's words without `--layer media|announcements`, which comes after what the
/// video is to do, and the layer it names (`None` when it names none: the media layer's video).
fn video_layer(args: &[String]) -> Result<(Vec<String>, Option<RowVideo>), String> {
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
fn announcement_end_said(end: sp_model::VideoEnd) -> String {
    let kept = format!("At the end: {}, kept with the item.", end.code());
    if RowVideo::Announcement.then(end) == end {
        kept
    } else {
        format!("{kept} On the Announcements layer it stops, as stop does.")
    }
}

impl crate::App {
    /// `playlist go ITEM [SLIDE] [in PLAYLIST]`: opens an item as a click on it does (so the
    /// continuous playlist follows on from it), and with a slide number puts that slide on screen.
    pub(crate) fn playlist_go(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "playlist go ITEM [SLIDE] [in PLAYLIST]   (ITEM by number, title or uid)";
        let (head, list) = match words.iter().rposition(|w| w.eq_ignore_ascii_case("in")) {
            Some(at) if at + 1 < words.len() => (&words[..at], Some(words[at + 1..].join(" "))),
            _ => (words, None),
        };
        // A last word that is a number, after an item, is the slide.
        let (item, slide) = match head {
            [item @ .., last] if !item.is_empty() && last.parse::<usize>().is_ok() => {
                (item.join(" "), last.parse::<usize>().ok())
            }
            item if !item.is_empty() => (item.join(" "), None),
            _ => return Err(usage.to_owned()),
        };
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
        let live = self.show.live().map(|at| at.presentation);
        self.with_state(|state| {
            state.services.show(list);
            state.services.chosen = Some(at);
            state.playlist_open = true;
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
                self.announce_clicked(what, from);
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
                    self.apply(vec![Command::ShowMedia(at)]);
                    Ok(Reply::done(format!("Showing {title}.")))
                }
                (crate::service::Item::MediaPlaylist { id, .. }, Some(1)) => {
                    let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                    if !state.media_playlists.iter().any(|playlist| playlist.id == *id) {
                        return Err(format!("The media playlist {title} has been deleted."));
                    }
                    self.play_media_playlist(*id);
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
            let presentation = self.show.presentations().get(song).ok_or("That song is gone.")?;
            if !(1..=presentation.slide_count()).contains(&number) {
                return Err(format!(
                    "{} has {} slides; there is no slide {number}.",
                    presentation.title,
                    presentation.slide_count()
                ));
            }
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
        crate::place_passage(&mut self.show, slot, passage, asked);
        if !(1..=count).contains(&number) {
            return Err(format!("{shown} has {count} slides; there is no slide {number}."));
        }
        self.apply(vec![Command::Select(slot), Command::GoTo(SlideRef { presentation: slot, slide: number - 1 })]);
        Ok(Reply::done(format!("{shown}: {}", self.live_words())))
    }

    /// `group NAME|LETTER [in SONG]`: the first slide of a group on screen, in the song on
    /// screen (or the one shown, or the one named), as the group's letter key does.
    pub(crate) fn ctl_group(&mut self, args: &[String]) -> Result<Reply, String> {
        let words = args.get(1..).unwrap_or_default();
        let (name, song) = match words.iter().rposition(|w| w.eq_ignore_ascii_case("in")) {
            Some(at) if at + 1 < words.len() => (words[..at].join(" "), Some(words[at + 1..].join(" "))),
            _ => (words.join(" "), None),
        };
        if name.trim().is_empty() {
            return Err("group NAME [in SONG]   (or a group's letter: A for Verse 1, C for the chorus…)".to_owned());
        }
        let at = match song {
            Some(song) => self.find_song(&song)?,
            None => self.show.live().map_or(self.show.selected(), |at| at.presentation),
        };
        let presentation = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
        // By the group's name, else by its letter.
        let mut index = 0;
        let mut found = None;
        for group in &presentation.groups {
            if same_name(&group.name, &name)
                && let Some(skip) = group.slides.iter().position(|slide| slide.enabled)
            {
                found = Some(index + skip);
                break;
            }
            index += group.slides.len();
        }
        let found = match found {
            Some(slide) => Some(SlideRef { presentation: at, slide }),
            None if name.trim().chars().count() == 1 => {
                self.apply(vec![Command::Select(at)]);
                let letter = name.trim().chars().next().unwrap_or(' ');
                self.show.group_start(sp_model::groups_for_key(letter))
            }
            None => None,
        };
        let mut groups: Vec<&str> = Vec::new();
        for group in &presentation.groups {
            if !groups.contains(&group.name.as_str()) {
                groups.push(group.name.as_str());
            }
        }
        let found = found.ok_or_else(|| {
            format!("{} has no group {}. Its groups: {}.", presentation.title, name.trim(), groups.join(", "))
        })?;
        self.apply(vec![Command::Select(at), Command::GoTo(found)]);
        Ok(Reply::done(self.live_words()))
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
        let usage = "video status | play | pause | restart | seek SECONDS | loop on|off | mute on|off \
            | end stop|clear|loop|next | starts-at|ends-at here|SECONDS|reset   [--layer media|announcements] \
            | video level [0-100]";
        // Which layer's video, as the preview block's row has the keys of either: the media
        // layer's unless `--layer announcements` says otherwise. The level is every video's.
        let (args, layer) = video_layer(args)?;
        let args = &args[..];
        if args.get(1).is_some_and(|word| word.eq_ignore_ascii_case("level")) {
            if layer.is_some() {
                return Err(
                    "The level is every video's, on either layer: video level [0-100], without --layer.".to_owned()
                );
            }
            return self.ctl_video_level(args);
        }
        let mute = args.get(1).is_some_and(|word| word.eq_ignore_ascii_case("mute"));
        // The row's SOUND key mutes the video the row shows (the Announcements layer's over the
        // slides first, `row_video`), and only with none there the video input on the Media
        // layer: `video mute` without --layer mutes what that key mutes.
        let layer = match layer {
            Some(layer) => layer,
            None if mute => self
                .running
                .as_ref()
                .and_then(|running| crate::studio::row_video(&running.home_state))
                .map_or(RowVideo::Media, |(of, _)| of),
            None => RowVideo::Media,
        };
        if layer == RowVideo::Media
            && mute
            && self.layer_video(RowVideo::Media).0.is_none()
            && let Some(id) = self.live_ndi_item().map(|item| item.id)
        {
            let muted = on_off(args.get(2))?;
            self.mute_ndi_media(id, muted);
            return Ok(Reply::done(format!("The NDI item's sound is {}.", if muted { "off" } else { "on" })));
        }
        let none = match layer {
            RowVideo::Media => "No video is playing behind the words.",
            RowVideo::Announcement => "No video is playing on the Announcements layer.",
        };
        let (live, player) = self.layer_video(layer);
        let Some(playing) = player.map(sp_video::Player::playing) else { return Err(none.to_owned()) };
        let (request, said) = match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some("status") => {
                let live = live.ok_or(none)?;
                let level = self.running.as_ref().map_or(100, |r| r.home_state.video_level);
                let mut data = live.points_json(level);
                data["position"] = serde_json::json!(live.position);
                data["playing"] = serde_json::json!(live.playing);
                data["muted"] = serde_json::json!(live.muted);
                let (start, end) = live.bounds();
                let end = end.map_or_else(|| "unknown".to_owned(), |end| format!("{end:.2} s"));
                let action = if live.in_playlist { "" } else { live.end_action.code() };
                return Ok(Reply::with(format!("At the end: {action}\nStarts at: {start:.2} s\nEnds at: {end}"), data));
            }
            Some("end") => {
                use sp_model::VideoEnd;
                let end = match args.get(2).map(String::as_str) {
                    Some("stop") => VideoEnd::Stop,
                    Some("clear") => VideoEnd::Clear,
                    Some("loop") => VideoEnd::Loop,
                    Some("next") => VideoEnd::Next,
                    _ => return Err(usage.to_owned()),
                };
                (VideoRequest::EndAction(end), String::new())
            }
            Some(point @ ("starts-at" | "ends-at")) => {
                let live = live.ok_or(none)?;
                let at = match args.get(2).map(String::as_str) {
                    Some("reset") => None,
                    Some("here") => player.map(sp_video::Player::position),
                    Some(seconds) => {
                        Some(seconds.parse::<f64>().ok().filter(|seconds| seconds.is_finite()).ok_or(usage)?)
                    }
                    None => return Err(usage.to_owned()),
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
                let (request, label) = if starts {
                    (VideoRequest::StartsAt(at), "Starts at")
                } else {
                    (VideoRequest::EndsAt(at), "Ends at")
                };
                (request, at.map_or_else(|| format!("{label}: reset."), |at| format!("{label}: {at:.2} s.")))
            }
            Some("play") if playing => return Ok(Reply::done("The video is playing already.")),
            Some("pause") if !playing => return Ok(Reply::done("The video is paused already.")),
            Some("play") => (VideoRequest::TogglePause, "Playing the video.".to_owned()),
            Some("pause") => (VideoRequest::TogglePause, "Paused the video.".to_owned()),
            Some("restart") => (VideoRequest::Restart, "The video starts again.".to_owned()),
            Some("seek") => {
                let to: f64 = args.get(2).and_then(|w| w.parse().ok()).filter(|s: &f64| *s >= 0.0).ok_or(usage)?;
                let length = player.and_then(sp_video::Player::duration);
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
                (VideoRequest::Seek(to), format!("The video is at {shown} seconds."))
            }
            Some("loop") => {
                let on = on_off(args.get(2))?;
                (VideoRequest::EndAction(sp_model::VideoEnd::from_looping(on)), String::new())
            }
            Some("mute") => {
                let on = on_off(args.get(2))?;
                (VideoRequest::Muted(on), format!("The video's sound is {}.", if on { "off" } else { "on" }))
            }
            _ => return Err(usage.to_owned()),
        };
        // Asked as the row's keys ask it, and carried out at once.
        self.with_state(|state| layer.ask(state, request));
        match layer {
            RowVideo::Media => self.handle_video(),
            RowVideo::Announcement => self.handle_announcement_video(),
        }
        // An end action (`end`, `loop`) is kept with the item: the reply says what will happen.
        let said = match (request, layer) {
            (VideoRequest::EndAction(end), RowVideo::Media) => self.video_end_said(end),
            (VideoRequest::EndAction(end), RowVideo::Announcement) => announcement_end_said(end),
            _ => said,
        };
        Ok(Reply::done(said))
    }

    /// The video a layer shows, as its handler finds it: what the window keeps of it, and its
    /// player. On the Announcements layer, the video of the item announced now
    /// (`handle_announcement_video`).
    fn layer_video(&self, layer: RowVideo) -> (Option<&crate::home::VideoLive>, Option<&sp_video::Player>) {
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

    /// `video level [0-100]`: every video's level, on either layer, as VOLUME under the preview
    /// and Settings › Sound set it: read, or set (`HomeState::set_video_level`) and given to every
    /// video playing at once (a muted one stays silent), kept with the settings.
    fn ctl_video_level(&mut self, args: &[String]) -> Result<Reply, String> {
        let usage = "video level [0-100]";
        match args {
            [_, _] => {
                let level = self.video_level();
                Ok(Reply::with(format!("Every video's level: {level}."), serde_json::json!({ "level": level })))
            }
            [_, _, typed] => {
                let level =
                    typed.trim_end_matches('%').parse::<u8>().ok().filter(|level| *level <= 100).ok_or(usage)?;
                self.with_state(|state| state.set_video_level(level));
                self.handle_video_level();
                Ok(Reply::with(format!("Every video's level is {level}."), serde_json::json!({ "level": level })))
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
    fn pick_source(&self) -> Result<(usize, bool), String> {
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
    fn video_end_said(&self, end: sp_model::VideoEnd) -> String {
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

    /// `media next|previous`: the next or previous picture or video in the media bin behind the
    /// words.
    pub(crate) fn media_step(&mut self, forward: bool) -> Result<Reply, String> {
        let count = self.show.media().len();
        if count == 0 {
            return Err("The media bin is empty.".to_owned());
        }
        let next = match self.show.live_media() {
            Some(at) if forward => (at + 1) % count,
            Some(at) => (at + count - 1) % count,
            None => 0,
        };
        self.apply(vec![Command::ShowMedia(next)]);
        Ok(Reply::done(format!("Showing {} behind the words.", self.show.media()[next].name)))
    }

    /// `media set ITEM scaling=fit|fill|stretch loop=on|off`: how a picture or video fills the screen.
    pub(crate) fn media_set(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "media set ITEM scaling=fit|fill|stretch loop=on|off";
        let settings: Vec<&String> = words.iter().filter(|w| w.contains('=')).collect();
        let name: Vec<&String> = words.iter().filter(|w| !w.contains('=')).collect();
        if settings.is_empty() || name.is_empty() {
            return Err(usage.to_owned());
        }
        let at = crate::control::find_media(
            self.show.media(),
            &name.iter().map(|w| w.as_str()).collect::<Vec<_>>().join(" "),
        )?;
        let item = self.show.media()[at].clone();
        let (mut fit, mut looping) = (item.fit, item.looping);
        let video = crate::media::is_video(&item.path);
        for setting in settings {
            let (key, value) = setting.split_once('=').unwrap_or_default();
            match key.to_lowercase().as_str() {
                "scaling" | "fit" => {
                    fit = match value.to_lowercase().as_str() {
                        "fit" => sp_model::ImageFit::Fit,
                        "fill" => sp_model::ImageFit::Fill,
                        "stretch" => sp_model::ImageFit::Stretch,
                        other => return Err(format!("scaling is fit, fill or stretch, not {other}.")),
                    }
                }
                "loop" if !video => return Err(format!("{} is a picture: loop is for videos.", item.name)),
                "loop" => looping = on_off(Some(&value.to_owned()))?,
                other => return Err(format!("{other} isn't a media setting: scaling, loop.")),
            }
        }
        let changes = self.show.set_media_look(at, fit, looping);
        if changes.media {
            self.refresh_output();
        }
        self.save_media_list();
        let scaling = match fit {
            sp_model::ImageFit::Fit => "fitted inside the screen",
            sp_model::ImageFit::Fill => "filling the screen",
            sp_model::ImageFit::Stretch => "stretched to the screen",
        };
        if !video {
            return Ok(Reply::done(format!("{}: {scaling}.", item.name)));
        }
        Ok(Reply::done(format!("{}: {scaling}, {}.", item.name, if looping { "looping" } else { "not looping" })))
    }

    /// `stage message TEXT | stage message clear`, and `stage layout SCREEN LAYOUT`.
    pub(crate) fn ctl_stage_more(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let result = match word.as_str() {
            "message" => {
                let text = args.get(2..).unwrap_or_default().join(" ");
                if text.trim().is_empty() {
                    Err("stage message TEXT | stage message clear".to_owned())
                } else if text.trim().eq_ignore_ascii_case("clear") {
                    self.with_state(|state| {
                        if std::mem::take(&mut state.stage_message_live) {
                            crate::showstate::stage_message(None);
                        }
                    });
                    self.sync_overlay();
                    Ok(Reply::done("The stage message is off."))
                } else {
                    let text = text.replace("\\n", "\n");
                    self.with_state(|state| {
                        crate::showstate::stage_message(Some(&text));
                        state.stage_message = text.clone();
                        state.stage_message_live = true;
                    });
                    self.sync_overlay();
                    Ok(Reply::done(format!("On the stage screens: \u{201c}{}\u{201d}", text.trim())))
                }
            }
            "layout" => match crate::stage_editor::layout_verb(args) {
                Some(verb) => self.stage_layout_change(verb, args.get(3..).unwrap_or_default()),
                None => self.stage_layout(args.get(2..).unwrap_or_default()),
            },
            "layouts" => self.stage_layouts(),
            "objects" => self.stage_objects(args.get(2..).unwrap_or_default()),
            "picture" => self.stage_picture(args.get(2..).unwrap_or_default()),
            "frame" => self.stage_frame(args.get(2..).unwrap_or_default()),
            _ => return None,
        };
        Some(result)
    }

    fn stage_layout(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "stage layout SCREEN LAYOUT   (screens and stage layouts by name or number)";
        let [screen, layout @ ..] = words else { return Err(usage.to_owned()) };
        if layout.is_empty() {
            return Err(usage.to_owned());
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let screens: Vec<String> = state.screens.iter().map(|s| s.name.clone()).collect();
        let screen_ids: Vec<sp_model::Uuid> = state.screens.iter().map(|s| s.id).collect();
        let at = find_by_id("screen", &screens, &screen_ids, screen)?;
        let layouts: Vec<String> = state.stage_layouts.iter().map(|l| l.name.clone()).collect();
        let layout_ids: Vec<sp_model::Uuid> = state.stage_layouts.iter().map(|l| l.id).collect();
        let which = find_by_id("stage layout", &layouts, &layout_ids, &layout.join(" "))
            .map_err(|problem| format!("{problem} The stage layouts: {}.", layouts.join(", ")))?;
        state.screens[at].stage_layout = Some(state.stage_layouts[which].id);
        state.screens_changed = true;
        Ok(Reply::done(format!("{} shows the stage layout {}.", screens[at], layouts[which])))
    }

    /// A stage layout by its name or number, as `stage layouts` lists them.
    /// `stage layout new [NAME] | duplicate LAYOUT [as NAME] | delete LAYOUT | rename LAYOUT to
    /// NAME | move LAYOUT up|down|N`: the Stage editor's keys over its list of layouts, through
    /// its own steps. A layout open in the editor stays open, wherever it went; one made isn't
    /// opened. A delete is at once, as the editor's, one step for undo; stage screens that
    /// showed it show the first layout.
    fn stage_layout_change(&mut self, verb: &str, words: &[String]) -> Result<Reply, String> {
        use crate::stage_editor::ListRequest;
        let usage = match verb {
            "new" => "stage layout new [NAME]",
            "duplicate" => "stage layout duplicate LAYOUT [as NAME]",
            "delete" => "stage layout delete LAYOUT",
            "rename" => "stage layout rename LAYOUT to NAME",
            _ => "stage layout move LAYOUT up|down|N",
        };
        // The editor asks nothing before any of these: a `--yes` is let by.
        let words: Vec<String> = words.iter().filter(|w| *w != "--yes").cloned().collect();
        let name_after = |at: usize, key: &str| -> Result<Option<String>, String> {
            match words.get(at..).unwrap_or_default() {
                [] => Ok(None),
                [said, name @ ..] if said.eq_ignore_ascii_case(key) && !name.join(" ").trim().is_empty() => {
                    Ok(Some(name.join(" ").trim().to_owned()))
                }
                _ => Err(usage.to_owned()),
            }
        };
        let (layout, name, place) = match verb {
            "new" => (None, Some(words.join(" ").trim().to_owned()).filter(|name| !name.is_empty()), None),
            _ => {
                let typed = words.first().ok_or(usage)?;
                let at = self.stage_layout_at(typed)?;
                match verb {
                    "duplicate" => (Some(at), name_after(1, "as")?, None),
                    "rename" => (Some(at), Some(name_after(1, "to")?.ok_or(usage)?), None),
                    "move" => match &words[1..] {
                        [place] => (Some(at), None, Some(place.to_lowercase())),
                        _ => return Err(usage.to_owned()),
                    },
                    _ if words.len() == 1 => (Some(at), None, None),
                    _ => return Err(usage.to_owned()),
                }
            }
        };
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let count = state.stage_layouts.len();
        let at = layout.unwrap_or_default();
        let was = state.stage_layouts.get(at).map(|layout| layout.name.clone()).unwrap_or_default();
        let (said, changed) = match verb {
            "new" | "duplicate" => {
                let request = if verb == "new" { ListRequest::New } else { ListRequest::Duplicate(at) };
                let made = crate::stage_editor::change_list(state, request).ok_or("That stage layout is gone.")?;
                let layout = &mut state.stage_layouts[made];
                if let Some(name) = name {
                    layout.name = name;
                }
                let made_as = if verb == "new" { "Made" } else { "Made a copy," };
                (format!("{made_as} the stage layout {}, number {}.", layout.name, made + 1), Some(made))
            }
            "delete" => {
                let layout = crate::stage_editor::take_out(state, at).ok_or_else(|| {
                    format!("{was} is the only stage layout, which stays: the stage screens need one.")
                })?;
                state.removed.push(crate::removed::Removed::StageLayout { at, layout });
                let first = state.stage_layouts.first().map(|layout| layout.name.clone()).unwrap_or_default();
                (
                    format!(
                        "Deleted the stage layout {was}. Undo puts it back. Stage screens that showed it show {first}."
                    ),
                    None,
                )
            }
            "rename" => {
                let name = name.unwrap_or_default();
                if was == name {
                    return Ok(Reply::done(format!("The stage layout is called {name} already.")));
                }
                state.stage_layouts[at].name.clone_from(&name);
                state.stage_layouts_changed = true;
                state.stage_rename = None;
                (format!("Renamed the stage layout {was} to {name}."), Some(at))
            }
            _ => {
                let to = match place.as_deref().unwrap_or_default() {
                    "up" => at.checked_sub(1),
                    "down" => (at + 1 < count).then_some(at + 1),
                    number => match number.parse::<usize>() {
                        Ok(n) if (1..=count).contains(&n) => Some(n - 1),
                        _ => return Err(usage.to_owned()),
                    },
                };
                let Some(to) = to.filter(|to| *to != at) else {
                    return Ok(Reply::done(format!("{was} is number {} of {count} already.", at + 1)));
                };
                crate::stage_editor::change_list(state, ListRequest::MoveTo(at, to));
                (format!("{was} is number {} of {count} now.", to + 1), Some(to))
            }
        };
        let layouts: Vec<String> = state.stage_layouts.iter().map(|layout| layout.name.clone()).collect();
        let layout = changed.and_then(|place| {
            let found = state.stage_layouts.get(place)?;
            Some(serde_json::json!({"name": found.name, "number": place + 1, "id": found.id.to_string()}))
        });
        Ok(Reply::with(said, serde_json::json!({"layout": layout, "layouts": layouts})))
    }

    pub(crate) fn stage_layout_at(&self, typed: &str) -> Result<usize, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let layouts: Vec<String> = state.stage_layouts.iter().map(|l| l.name.clone()).collect();
        let ids: Vec<sp_model::Uuid> = state.stage_layouts.iter().map(|l| l.id).collect();
        find_by_id("stage layout", &layouts, &ids, typed)
            .map_err(|problem| format!("{problem} The stage layouts: {}.", layouts.join(", ")))
    }

    /// Puts a changed stage layout in place, to be saved; the Edit view, if it has the layout
    /// open, opens it again as it now is.
    pub(crate) fn put_stage_layout(&mut self, at: usize, layout: sp_model::ThemeTemplate) {
        self.with_state(|state| {
            state.stage_layouts[at] = layout;
            state.stage_layouts_changed = true;
            let open = state.editing.as_ref().is_some_and(|d| crate::stage_editor::is_stage(d) && d.at.slide == at);
            if open {
                state.editing = crate::stage_editor::draft(state, at);
            }
        });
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

    /// `stage picture LAYOUT main|SCREEN|off`: the layout's screen picture shows that audience
    /// screen (one is added, at the top right, if it has none); `off` takes its screen pictures
    /// away.
    fn stage_picture(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "stage picture LAYOUT main|SCREEN|off   (a picture of what an audience screen shows, live)";
        let [layout, source @ ..] = words else { return Err(usage.to_owned()) };
        if source.is_empty() {
            return Err(usage.to_owned());
        }
        let at = self.stage_layout_at(layout)?;
        let source = source.join(" ");
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let mut changed = crate::stage::normalized(&state.stage_layouts[at]);
        let name = changed.name.clone();
        let is_picture = |o: &sp_model::Object| matches!(o.kind, sp_model::ObjectKind::Screen { .. });
        if source.eq_ignore_ascii_case("off") {
            let before = changed.objects.len();
            changed.objects.retain(|o| !is_picture(o));
            let gone = before - changed.objects.len();
            self.put_stage_layout(at, changed);
            return Ok(Reply::done(match gone {
                0 => format!("{name} has no screen picture."),
                1 => format!("Took the screen picture off {name}."),
                n => format!("Took {n} screen pictures off {name}."),
            }));
        }
        let audience: Vec<&crate::screens::Screen> =
            state.screens.iter().filter(|s| s.kind == crate::screens::Kind::Audience).collect();
        let wanted = if source.eq_ignore_ascii_case("main") {
            None
        } else {
            let names: Vec<String> = audience.iter().map(|s| s.name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = audience.iter().map(|s| s.id).collect();
            if let Some(stage) =
                state.screens.iter().find(|s| s.kind == crate::screens::Kind::Stage && same_name(&s.name, &source))
            {
                return Err(format!(
                    "{} is a stage screen; a screen picture shows an audience screen: main, {}.",
                    stage.name,
                    names.join(", ")
                ));
            }
            let found = find_by_id("audience screen", &names, &ids, &source)
                .map_err(|problem| format!("{problem} The audience screens: main, {}.", names.join(", ")))?;
            Some(audience[found].id)
        };
        let listed: Vec<(sp_model::Uuid, String)> = audience.iter().map(|s| (s.id, s.name.clone())).collect();
        let shown_name = crate::stage_editor::screen_object_name(wanted, &listed);
        let place = match changed.objects.iter_mut().find(|o| is_picture(o)) {
            Some(object) => {
                if let sp_model::ObjectKind::Screen { screen, .. } = &mut object.kind {
                    *screen = wanted;
                }
                object.name = shown_name;
                object.frame
            }
            None => {
                let mut object = sp_model::Object::screen(wanted);
                object.name = shown_name;
                let place = object.frame;
                changed.objects.push(object);
                place
            }
        };
        let describe = |id: Option<sp_model::Uuid>| match id.and_then(|id| listed.iter().find(|(have, _)| *have == id))
        {
            Some((_, name)) => name.clone(),
            None => format!(
                "the main audience screen ({})",
                listed.first().map_or("there is none".to_owned(), |(_, name)| name.clone())
            ),
        };
        let place = place.unwrap_or(sp_model::SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 });
        let said = format!(
            "{name} shows what {} shows, at x={:.0} y={:.0} w={:.0} h={:.0}.",
            describe(wanted),
            place.x,
            place.y,
            place.w,
            place.h
        );
        self.put_stage_layout(at, changed);
        Ok(Reply::done(said))
    }

    /// `stage frame LAYOUT OBJECT x=… y=… w=… h=…`: where one of a stage layout's objects sits,
    /// in the stage's pixels (1920 × 1080). OBJECT is its number in `stage objects` or its name.
    fn stage_frame(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "stage frame LAYOUT OBJECT x=… y=… w=… h=…";
        let [layout, object, settings @ ..] = words else { return Err(usage.to_owned()) };
        if settings.is_empty() {
            return Err(usage.to_owned());
        }
        let at = self.stage_layout_at(layout)?;
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let current = &state.stage_layouts[at];
        let objects = crate::stage::objects(current);
        let names: Vec<String> = objects.iter().map(|o| o.name.clone()).collect();
        let ids: Vec<sp_model::Uuid> = objects.iter().map(|o| o.id).collect();
        let index = find_by_id("object", &names, &ids, object)
            .map_err(|problem| format!("{problem} {}'s objects: {}.", current.name, names.join(", ")))?;
        let was = objects[index].frame.unwrap_or(sp_model::SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 });
        let frame = crate::slide_cli::set_frame(was, settings)?;
        let name = names[index].clone();
        let changed = crate::stage::with_frame(current, index, frame);
        let layout_name = current.name.clone();
        self.put_stage_layout(at, changed);
        Ok(Reply::done(format!(
            "{layout_name}: {name} at x={:.0} y={:.0} w={:.0} h={:.0}.",
            frame.x, frame.y, frame.w, frame.h
        )))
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

    /// `test bars|grid|white|off`: a test pattern on the audience screens, for lining up a projector.
    pub(crate) fn ctl_test(&mut self, args: &[String]) -> Result<Reply, String> {
        let pattern = match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some("bars" | "colorbars" | "colourbars") => Some(crate::props::TestPattern::ColorBars),
            Some("grid") => Some(crate::props::TestPattern::Grid),
            Some("white") => Some(crate::props::TestPattern::White),
            Some("off") => None,
            _ => return Err("test bars | grid | white | off".to_owned()),
        };
        self.with_state(|state| state.test_pattern = pattern);
        self.sync_overlay();
        Ok(Reply::done(match pattern {
            Some(crate::props::TestPattern::ColorBars) => "Colour bars on the audience screens.",
            Some(crate::props::TestPattern::Grid) => "A grid on the audience screens.",
            Some(crate::props::TestPattern::White) => "White on the audience screens.",
            None => "The test pattern is off.",
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{RowVideo, announcement_end_said, same_name, video_layer};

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
}
