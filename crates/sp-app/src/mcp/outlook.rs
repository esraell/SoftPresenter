//! What an assistant's command would do to what is up, for the question Live lock asks
//! (`confirm`): said as a volunteer knows it (what would go up, by its title, slide and first
//! words, or what would come off), and what the person's yes is tied to.
//!
//! The words of a command alone don't say what it does: `next` puts up whatever comes after the
//! slide on screen when it is carried out, not when it was asked about. So the yes is tied to
//! what the command names (`App::named_now`), and beside it to:
//!
//! - what is up that it goes on from ([`leans_on`]): each row Live lock asks about is listed, by
//!   hand, with the parts of the screens its effect depends on, and one that isn't is tied to
//!   all of them;
//! - what would come of it: the very plan the command carries out, or what the show would put on
//!   (`commands::show::foresee`), each slide by its song's id and revision;
//! - where it does more than its words say (a macro's steps, a slide's own), or what would come of
//!   it can't be seen before, everything kept that it may put up ([`Part::Kept`]): the messages,
//!   props, macros, songs, playlists, themes and media, by their revisions. A macro's steps name a
//!   message by its id: its words may be others by the time the yes comes.
//!
//! If any of it moved after the person was asked, the call is `changed` and is asked again. No
//! clock is in it: where a video or a track is, how long a slide has been up, or what a timer
//! says never ends a question.

use serde_json::{Value, json};

use sp_model::ShowAction;

use super::{plain_line, quoted_in_window, quoted_name};
use crate::commands::catalog::{Access, Kind as Of, Param, Spec};
use crate::commands::codes::Code;
use crate::commands::perform::Step;
use crate::commands::resolve::Parsed;
use crate::commands::show;
use crate::control::Reply;
use crate::control::revs::{Reader, rev_of, song_rev};
use crate::i18n::{t, tf, tn};
use crate::versions::split_at;

/// The most letters the steps of a macro, or of a slide, may take in a question: about a hundred
/// lines of the window's list, which scrolls. More than that isn't asked about, but refused.
const STEPS_MOST: usize = 4000;

/// The refusal of a command whose steps don't fit in the question.
const TOO_MANY_STEPS: &str = "This runs more steps than SoftPresenter can show in the question it asks in its window while Live lock is on, so nothing was asked or done. The person can run it at the computer.";

/// A part of what is up, or of what the operator set, that a command may go on from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    /// The slide on screen, or the place kept once it was cleared; its builds; its words hidden.
    Slides,
    /// The slide on screen alone, for what takes it off: its song, and its place there unless it
    /// goes on to the next by itself (a loop before the service).
    Showing,
    /// The picture or video behind the words.
    Media,
    /// The same for what takes it off: the media playlist that plays there, whichever of its
    /// items it is at, or else the picture or video.
    Behind,
    /// The media playlist that plays there.
    Cycle,
    /// What plays on the Announcements layer.
    Announced,
    /// The track, and whether it is paused.
    Audio,
    Message,
    /// The message on the stage screens.
    StageMessage,
    Props,
    /// Whose screen is shown over AirPlay.
    Mirror,
    /// The theme version the screens are in.
    Version,
    /// The songs, all of them.
    Songs,
    /// The translations and options passages are made with.
    Bible,
    /// The sound desk and the switcher, as last heard from them.
    Gear,
    /// Everything kept that a macro, a slide's own steps or a playlist's item may put up.
    Kept,
}

const ALL: &[Part] = &[
    Part::Slides,
    Part::Media,
    Part::Cycle,
    Part::Announced,
    Part::Audio,
    Part::Message,
    Part::StageMessage,
    Part::Props,
    Part::Mirror,
    Part::Version,
    Part::Songs,
    Part::Bible,
    Part::Gear,
    Part::Kept,
];

/// What a slide's own steps may go on from or put up: they reach no sound desk or switcher.
const RUNS: &[Part] = &[
    Part::Slides,
    Part::Media,
    Part::Cycle,
    Part::Announced,
    Part::Audio,
    Part::Message,
    Part::StageMessage,
    Part::Props,
    Part::Version,
    Part::Songs,
    Part::Bible,
    Part::Kept,
];

/// What is up, all of it: what Clear All takes off, and what the audience and stage switches
/// bring back or hide.
const UP: &[Part] =
    &[Part::Showing, Part::Behind, Part::Announced, Part::Audio, Part::Message, Part::StageMessage, Part::Props];

/// The parts `clear WHAT` takes off.
fn taken_off(what: &str) -> &'static [Part] {
    use crate::control::Clearing;
    use sp_engine::Layer;
    match crate::control::clearing(what) {
        Ok(Clearing::Layer(Layer::Slides)) => &[Part::Showing],
        Ok(Clearing::Layer(Layer::Media)) => &[Part::Behind],
        Ok(Clearing::Layer(Layer::Props)) => &[Part::Props],
        Ok(Clearing::Layer(Layer::Messages)) => &[Part::Message],
        Ok(Clearing::Layer(Layer::Audio)) => &[Part::Audio],
        Ok(Clearing::Layer(Layer::Announcements) | Clearing::Announcements) => &[Part::Announced],
        Ok(Clearing::All | Clearing::Layer(Layer::Masks)) | Err(_) => UP,
    }
}

/// The parts of what is up that a row's effect depends on: none for one whose words, and what
/// they name, say all of it (`go River 2`). `None` for a row nobody has classed, which
/// is tied to every part.
pub(super) fn leans_on(id: &str) -> Option<&'static [Part]> {
    Some(match id {
        "next" | "next.aim" | "previous" | "previous.aim" | "first" | "last" | "words.hide" | "words.show"
        | "pick.slide" | "pick.step" | "show-picked" | "show-all" | "group" | "hotkey" => &[Part::Slides],
        // A macro may step, clear or show anything.
        "macro.run" => ALL,
        "media.next" | "media.previous" => &[Part::Media, Part::Cycle],
        // One that always plays on the Announcements layer is stopped there.
        "media-playlist.stop" => &[Part::Cycle, Part::Announced],
        "video.play" | "video.pause" | "video.restart" | "video.seek" | "video.mute" => &[Part::Media, Part::Announced],
        "announce.stop" => &[Part::Announced],
        "audio.pause" | "audio.pause-set" | "audio.stop" | "audio.next" | "audio.previous" | "audio.seek" => {
            &[Part::Audio]
        }
        "message.hide" => &[Part::Message],
        // They take off, or bring back, whatever is up (`clear`: see `taken_off`).
        "clear" | "audience" | "stage" => UP,
        // A room's screens go over to what is up here (`take`), or, at the box, to its own show
        // or away from it.
        "room.take" | "room.main-disconnect" | "room.main-connect" => UP,
        "stage.message-clear" => &[Part::StageMessage],
        "mirror.stop" | "mirror.switch" => &[Part::Mirror],
        // One thing after another, each found as it comes round.
        "media-playlist.play" | "announce.media-playlist" => &[Part::Kept],
        "version.off" | "version.keep" => &[Part::Version],
        "bible" => &[Part::Bible],
        // Found inside a song its words name in one run (`object delete slide SONG N OBJECT`).
        "object.delete" => &[Part::Songs],
        "mixer.toggle" | "mixer.level" | "mixer.softkey" | "atem.cut" | "atem.auto" | "atem.dsk" | "atem.dsk-tie"
        | "atem.macro-stop" => &[Part::Gear],
        "go" | "go.aim" | "playlist.go" | "select" | "continuous" | "view" | "identify" | "test" | "stage.message"
        | "stage.layout" | "media.show" | "video.level-set" | "message.show" | "message.show-text" | "prop.show"
        | "prop.hide" | "timer.start" | "timer.stop" | "timer.reset" | "value.set" | "value.set-many"
        | "value.clear" | "value.next" | "value.prev" | "value.current" | "announce" | "announce.media"
        | "audio.play" | "audio.volume" | "audio.mute" | "audio.shuffle" | "audio.through" | "audio.crossfade"
        | "audio.loop" | "voxlive.show" | "voxlive.refresh" | "canva.stop" | "mixer.mute" | "mixer.unmute"
        | "mixer.pan" | "mixer.scene" | "atem.program" | "atem.preview" | "atem.usk" | "atem.macro-run"
        | "atem.stream" | "atem.record" | "atem.audio-set" | "deck.page" | "library.open" | "playlist.open"
        | "version.use" | "view.words" | "notices.seen" | "notices.clear" | "output.test" | "screen.add"
        | "screen.add-ndi" | "screen.set" | "screen.set-ndi" | "screen.voxlive" => &[],
        // What a deletion takes is named by its words, and what it finds is in its plan.
        "stage.layout-delete"
        | "media.delete"
        | "timer.delete"
        | "value.remove"
        | "source.remove"
        | "output.remove"
        | "message.delete"
        | "prop.delete"
        | "macro.delete"
        | "audio.playlist.delete"
        | "audio.track.remove"
        | "media-playlist.remove"
        | "media-playlist.delete"
        | "deck.clear"
        | "deck.clear-all"
        | "bible.remove"
        | "song.delete"
        | "playlist.delete"
        | "playlist.remove"
        | "library.delete"
        | "library.remove"
        | "song.arrangement.delete"
        | "catalog.remove"
        | "songbook.remove"
        | "songs.find-undo"
        | "theme.delete"
        | "theme.template-delete"
        | "version.remove"
        | "slide.delete"
        | "screen.delete"
        | "remote.forget" => &[],
        // An edit to what is up is named by its words, and what it changes is in its plan.
        "video.loop" | "video.end" | "video.starts-at" | "video.ends-at" => &[Part::Media, Part::Announced],
        "media.set"
        | "media.input.set"
        | "media.input.mute"
        | "backdrop.clear"
        | "stage.picture"
        | "stage.frame"
        | "stage.layout-move"
        | "timer.set"
        | "value.edit"
        | "source.resume"
        | "source.pause"
        | "macro.add"
        | "macro.remove"
        | "macro.step"
        | "macro.move"
        | "playlist.add"
        | "playlist.move"
        | "playlist.header"
        | "playlist.media"
        | "playlist.media-playlist"
        | "playlist.placeholder"
        | "playlist.passage"
        | "playlist.fill"
        | "song.new-into"
        | "song.duplicate"
        | "message.set"
        | "prop.set"
        | "prop.set-picture"
        | "prop.link"
        | "audio.track.move"
        | "media-playlist.add"
        | "media-playlist.on"
        | "media-playlist.off"
        | "media-playlist.seconds"
        | "media-playlist.item-seconds"
        | "media-playlist.announce"
        | "voxlive.look-set"
        | "voxlive.disconnect"
        | "canva.presentation"
        | "canva.divider"
        | "mixer.follow-off"
        | "mixer.follow-clear"
        | "atem.keyer"
        | "atem.dsk-sources"
        | "atem.dsk-premultiplied"
        | "room.detach"
        | "room.release"
        | "settings.set"
        | "playlist.item-show-with" => &[],
        "theme.main"
        | "theme.box"
        | "theme.template"
        | "theme.link"
        | "theme.template-add"
        | "theme.template-duplicate"
        | "theme.template-copy-to"
        | "theme.template-move"
        | "version.add" => &[],
        "song.rename"
        | "song.theme"
        | "song.transition"
        | "song.info-set"
        | "song.words"
        | "song.loop"
        | "song.steps"
        | "song.reload"
        | "song.arrangement.use"
        | "song.arrangement.set"
        | "song.arrangement.chorus-after"
        | "catalog.use-newer"
        | "timelychurch.use-newer" => &[],
        "slide.text" | "slide.style" | "slide.frame" | "slide.add" | "slide.add-blank" | "slide.add-media"
        | "slide.duplicate" | "slide.move" | "slide.group" | "slide.label" | "slide.notes" | "slide.enable"
        | "slide.disable" | "slide.checked" | "slide.hotkey" | "slide.transition" | "slide.go-next"
        | "slide.template" | "slide.media" | "slide.macro" | "slide.timer" | "slide.web-off" | "slide.link" => &[],
        // The object is found inside what its words name in one run.
        "object.add" | "object.add-media" | "object.set" | "object.duplicate" | "object.order" | "object.rename"
        | "object.hide" | "object.lock" | "object.build" => &[Part::Songs],
        // Which songs, which change or which question isn't in their words.
        "song.reload-all" | "canva.sync" | "undo" | "redo" | "notices.answer" | "notices.answer-mirror" => ALL,
        _ => return None,
    })
}

/// Whether a row's plan says the same from one moment to the next while nothing it acts on
/// changes, so that a yes may be tied to it: not one with a time in it that goes on by itself.
fn plan_stands(id: &str) -> bool {
    !["video.", "audio.", "timer.", "source.", "output.", "notices.", "remote."].iter().any(|area| id.starts_with(area))
}

/// The words a command gives its things by, each found to be one word (or the list its row takes):
/// `None` when they don't read so (`playlist rename 3 to Good Friday`, whose name is two words),
/// and what they name isn't known.
fn named_in(parsed: &Parsed) -> Option<serde_json::Map<String, Value>> {
    crate::commands::structured::params_of(parsed.spec, &parsed.words).ok()
}

/// The row an assistant's words are, and what they name, without the playlists' order that may be
/// sent with them (`--rev REV`), which is no word of the row's.
pub(super) fn read_names(args: &[String]) -> Option<(Parsed, serde_json::Map<String, Value>)> {
    let (args, _) = crate::control::playlist_order_words(args);
    let parsed = crate::commands::resolve::resolve(args)?;
    let named = named_in(&parsed)?;
    Some((parsed, named))
}

/// What a command would do, for the question.
pub(super) enum Outlook {
    /// Worth asking about: what it would do, in the window's words, and what a yes is tied to
    /// beside what it names.
    Ask { said: String, tie: String },
    /// It would change nothing, or be refused: the reply it would give, and nobody is asked.
    Answer(Box<Reply>),
}

impl crate::App {
    /// What an assistant's command would do now, for the question Live lock asks. Nothing is
    /// changed.
    pub(super) fn outlook(&self, args: &[String], reader: Reader) -> Outlook {
        // A playlist's order sent with it (`--rev REV`) is checked as it is carried out.
        let (args, _) = crate::control::playlist_order_words(args);
        let Some(mut parsed) = crate::commands::resolve::resolve(args) else {
            return Outlook::Ask { said: spelt_out(None, args, &[]), tie: self.parts(ALL).to_string() };
        };
        parsed.dry_for = Some(reader);
        let spec = parsed.spec;
        let up = match spec.id {
            "clear" => self.parts(taken_off(parsed.rest().first().map_or("all", String::as_str))),
            id => self.parts(leans_on(id).unwrap_or(ALL)),
        };
        let quoted = quoted_in_window;
        if let Some(seen) = show::foresee(self, &parsed) {
            crate::control::forget_noted();
            return match seen {
                Err(refused) => Outlook::Answer(Box::new(refused.0)),
                Ok(seen) => match seen.nothing(self) {
                    Some(reply) => Outlook::Answer(Box::new(reply)),
                    None => {
                        let mut said = seen.asked(self, quoted);
                        // What a slide does of its own as it goes up is agreed to with it.
                        let does = seen.puts_on().map(|at| self.slide_steps(at)).unwrap_or_default();
                        let more = match (does.is_empty(), seen.starts_unseen()) {
                            (false, _) => RUNS,
                            (true, true) => &[Part::Bible, Part::Kept],
                            (true, false) => &[],
                        };
                        if !does.is_empty() {
                            let Some(steps) = self.steps_asked(&does) else { return too_many_steps() };
                            said = tf(
                                "mcp.confirm.also",
                                "{what} That slide also does this: {steps}",
                                &[("what", &said), ("steps", &steps)],
                            );
                        }
                        let up = json!([up, self.parts(more)]);
                        Outlook::Ask { said, tie: json!({"up": up, "then": seen.tie(self)}).to_string() }
                    }
                },
            };
        }
        // What can't be seen before is tied to all it may come from: an effect on the show that
        // couldn't be worked out, or words that don't say which things they name.
        let names_things =
            spec.params.iter().any(|param| matches!(crate::control::dry::bare(param), Param::Name { .. }));
        let unseen = show::foresees(spec.id) || (names_things && named_in(&parsed).is_none());
        let up = if unseen { self.parts(ALL) } else { up };
        if spec.id == "macro.run"
            && let Some(made) = self.macro_named(&parsed)
        {
            crate::control::forget_noted();
            let Some(steps) = self.steps_asked(&made.actions) else { return too_many_steps() };
            let steps = match steps.is_empty() {
                true => t("mcp.confirm.no_steps", "(it has no steps)").to_owned(),
                false => steps,
            };
            let said = tf(
                "mcp.confirm.macro",
                "Run the macro {macro}: {steps}",
                &[("macro", &quoted(&made.name)), ("steps", &steps)],
            );
            return Outlook::Ask { said, tie: json!({"up": up, "then": rev_of(made)}).to_string() };
        }
        let mut then = Value::Null;
        let mut said = None;
        // A screen's setup is carried out by an assistant's own rules (`mcp_screen_setup`), never
        // by its row's plan: nothing is read from that.
        if let Some(run) = spec.run.filter(|_| spec.access != Access::Setup) {
            match (run.plan)(self, &parsed) {
                Err(refused) => return Outlook::Answer(Box::new(refused.0)),
                Ok(plan) => {
                    if plan_stands(spec.id) {
                        then = json!([plan.words(), plan.data(), plan.changed(self)]);
                    }
                    said = match &plan.step {
                        Step::Message(planned) => planned.asked(self, quoted),
                        Step::Media(planned) => planned.asked(quoted),
                        _ => None,
                    };
                }
            }
        }
        if said.is_none() {
            said = self.asked_without_a_plan(&parsed, quoted);
        }
        // Another track, which no plan names: by its id, not only by the name the question has.
        if let ("audio.next" | "audio.previous", Some(state)) =
            (spec.id, self.running.as_ref().map(|running| &running.home_state))
            && let Some(playing) = state.audio_playing.track
            && let Some((asked, tie)) = track_asked(&state.audio, playing, spec.id == "audio.next")
        {
            (said, then) = (Some(asked), tie);
        }
        // A song on the Announcements layer: the slide it starts on, and the yes is for the song as it
        // is now. A slide moved, changed or put before it since is asked about again.
        if let Some(at) = self.announced_from(&parsed)
            && let Some((asked, tie)) = song_asked(&self.show, at)
        {
            (said, then) = (Some(asked), tie);
        }
        crate::control::forget_noted();
        let said = said.unwrap_or_else(|| spelt_out(Some(spec), args, &self.names_of(&parsed)));
        Outlook::Ask { said, tie: json!({"up": up, "then": then}).to_string() }
    }

    /// What a step of the show (`next`, `previous`, `first`, `last`) would do now, for the question
    /// `sp mcp` asks; `None` for any other command, or a step refused.
    pub(super) fn step_foreseen(&self, args: &[String]) -> Option<Value> {
        let seen = show::foresee(self, &crate::commands::resolve::resolve(args)?);
        crate::control::forget_noted();
        seen?.ok()?.step(self)
    }

    /// The macro `macro run` names, found as it finds it.
    fn macro_named(&self, parsed: &Parsed) -> Option<&crate::macros::Macro> {
        let macros = &self.running.as_ref()?.home_state.macros;
        let names: Vec<String> = macros.iter().map(|made| made.name.clone()).collect();
        let ids: Vec<sp_model::Uuid> = macros.iter().map(|made| made.id).collect();
        macros.get(crate::commands::ids::find("macro", &names, &ids, &parsed.rest().join(" ")).ok()?)
    }

    /// What a slide does of its own when it goes on screen: its actions, and its macros' steps.
    fn slide_steps(&self, at: sp_engine::SlideRef) -> Vec<ShowAction> {
        let slide = self.show.presentations().get(at.presentation).and_then(|song| song.slide(at.slide));
        let macros = self.running.as_ref().map(|running| running.home_state.macros.as_slice()).unwrap_or_default();
        slide.map(|(_, slide)| crate::macros::slide_does(slide, macros, true, |_| false)).unwrap_or_default()
    }

    /// The song and first slide a "Go to Presentation" step puts on, found as running it finds them.
    fn step_slide(&self, step: &ShowAction) -> Option<sp_engine::SlideRef> {
        let ShowAction::Song { .. } = step else { return None };
        self.first_slide(crate::macros::step_song(&self.show, &self.running.as_ref()?.home_state, step)?)
    }

    /// The song `announce SONG [--slide N]` names, by its place among the songs.
    fn announced_song(&self, parsed: &Parsed) -> Option<usize> {
        let (song, _) = split_at(parsed.rest(), "--slide");
        (parsed.spec.id == "announce").then(|| self.find_song_as_is(&song.join(" ")).ok()).flatten()
    }

    /// The slide it would start on, found as it finds it.
    fn announced_from(&self, parsed: &Parsed) -> Option<sp_engine::SlideRef> {
        let presentation = self.announced_song(parsed)?;
        match split_at(parsed.rest(), "--slide").1 {
            Some([slide]) => {
                let slide = self.go_slide(presentation, Some(slide)).ok()?;
                Some(sp_engine::SlideRef { presentation, slide })
            }
            Some(_) => None,
            None => self.first_slide(presentation),
        }
    }

    /// The first slide of a song that is shown.
    fn first_slide(&self, at: usize) -> Option<sp_engine::SlideRef> {
        let song = self.show.presentations().get(at)?;
        let slide = song.order().into_iter().find(|slide| song.slide(*slide).is_some_and(|(_, one)| one.enabled))?;
        Some(sp_engine::SlideRef { presentation: at, slide })
    }

    /// The steps of a macro or a slide for the question, numbered, in the window's words: each
    /// with the name of what it acts on and the words it would put up, and what the slide it goes
    /// to does in turn. `None` when they don't fit ([`STEPS_MOST`]).
    fn steps_asked(&self, steps: &[ShowAction]) -> Option<String> {
        let mut left = STEPS_MOST;
        self.steps_said(steps, 0, &mut left)
    }

    fn steps_said(&self, steps: &[ShowAction], depth: u8, left: &mut usize) -> Option<String> {
        // A chain of slides setting each other going stops here (`App::run_actions`).
        if depth >= crate::MAX_ACTION_CHAIN {
            return Some(String::new());
        }
        let state = &self.running.as_ref()?.home_state;
        let mut said = Vec::new();
        for (at, step) in steps.iter().enumerate() {
            let mut line = format!("{}. {}", at + 1, self.action_named(step, quoted_in_window));
            let goes_to = self.step_slide(step);
            let words = match step {
                ShowAction::Message { id, show: true } => {
                    let message = state.messages.iter().find(|message| message.id == *id);
                    message.map(|message| crate::commands::messages::one_line(&message.text))
                }
                ShowAction::Prop { id, show: true } => {
                    let prop = state.props.iter().find(|prop| prop.id == *id);
                    prop.map(|prop| show::words_line(&prop.slide))
                }
                ShowAction::Announce { .. } => {
                    let song = crate::macros::step_song(&self.show, state, step);
                    song.and_then(|at| self.first_slide(at)).map(|at| show::slide_line(&self.show, at))
                }
                _ => goes_to.map(|at| show::slide_line(&self.show, at)),
            };
            if let Some(words) = words.filter(|words| !words.trim().is_empty()) {
                line.push_str(&format!(" ({})", quoted_in_window(&words)));
            }
            *left = left.checked_sub(line.chars().count())?;
            if let Some(at) = goes_to {
                let more = self.steps_said(&self.slide_steps(at), depth + 1, left)?;
                if !more.is_empty() {
                    line = tf(
                        "mcp.confirm.also",
                        "{what} That slide also does this: {steps}",
                        &[("what", &line), ("steps", &format!("[{more}]"))],
                    );
                }
            }
            said.push(line);
        }
        Some(said.join("; "))
    }

    /// The songs a command would open, which reads each again first if its file changed outside:
    /// the slide it puts on, and those its steps, or that slide's, go to.
    pub(super) fn songs_opened(&self, args: &[String]) -> Vec<usize> {
        let (args, _) = crate::control::playlist_order_words(args);
        let Some(parsed) = crate::commands::resolve::resolve(args) else { return Vec::new() };
        let first = show::foresee(self, &parsed).and_then(Result::ok).and_then(|seen| seen.puts_on());
        let mut slides: Vec<sp_engine::SlideRef> = first.into_iter().collect();
        if parsed.spec.id == "macro.run"
            && let Some(made) = self.macro_named(&parsed)
        {
            slides.extend(made.actions.iter().filter_map(|step| self.step_slide(step)));
        }
        crate::control::forget_noted();
        // Each slide's own steps after it, each slide once.
        let mut at = 0;
        while let Some(slide) = slides.get(at).copied() {
            let next: Vec<_> = self.slide_steps(slide).iter().filter_map(|step| self.step_slide(step)).collect();
            slides.extend(next.into_iter().filter(|next| !slides.contains(next)).collect::<Vec<_>>());
            at += 1;
        }
        let announced = self.announced_song(&parsed);
        crate::control::forget_noted();
        // The song on screen isn't opened again: its file is asked about where it is used.
        let live = self.show.live().map(|at| at.presentation);
        let mut songs: Vec<usize> =
            slides.iter().map(|slide| slide.presentation).chain(announced).filter(|at| Some(*at) != live).collect();
        songs.sort_unstable();
        songs.dedup();
        songs
    }

    /// What rows not on plan and apply would put up: a passage's first verse, a picture or video
    /// of the media bin, a media playlist with how much it holds and what comes first; and the
    /// switcher's macro by its name.
    fn asked_without_a_plan(&self, parsed: &Parsed, quoted: impl Fn(&str) -> String) -> Option<String> {
        match parsed.spec.id {
            "bible" if parsed.words.iter().any(|word| word == "--show") => {
                let mut typed: Vec<&str> =
                    parsed.rest().iter().map(String::as_str).filter(|word| *word != "--show").collect();
                // The mark is for the app to compare, not part of what the person is asked.
                if let Some(at) = typed.iter().position(|word| *word == "--expect") {
                    typed.drain(at..(at + 2).min(typed.len()));
                }
                Some(tf(
                    "mcp.confirm.passage",
                    "Show the first verse of {passage} on the audience screens.",
                    &[("passage", &quoted_name(&typed.join(" "), usize::MAX))],
                ))
            }
            "media.show" => {
                let bin = self.show.media();
                let item = bin.get(crate::control::find_media(bin, &parsed.rest().join(" ")).ok()?)?;
                Some(tf("mcp.confirm.media", "Show {item} behind the words.", &[("item", &quoted(&item.name))]))
            }
            "media-playlist.play" | "announce.media-playlist" => {
                let state = &self.running.as_ref()?.home_state;
                let lists = &state.media_playlists;
                let names: Vec<String> = lists.iter().map(|list| list.name.clone()).collect();
                let ids: Vec<sp_model::Uuid> = lists.iter().map(|list| list.id).collect();
                let (typed, from) = split_at(parsed.rest(), "--from");
                let typed = typed.join(" ");
                let list = lists.get(crate::commands::ids::find("media playlist", &names, &ids, &typed).ok()?)?;
                let layer = parsed.spec.id == "announce.media-playlist"
                    || crate::announcements::starts_announced(state, list.id);
                let items = match layer {
                    true => self.announcement_playlist_media(list.id, false),
                    false => self.playlist_media(list.id),
                };
                let first = match from {
                    Some(item) => crate::control::find_media(self.show.media(), &item.join(" ")).ok()?,
                    None => *items.first()?,
                };
                let first = self.show.media().get(first)?;
                let (list, first, n) = (quoted(&list.name), quoted(&first.name), items.len() as u64);
                let named: &[(&str, &str)] = &[("playlist", &list), ("first", &first)];
                Some(match layer {
                    true => tn(
                        "mcp.confirm.announce_playlist",
                        n,
                        "Play the media playlist {playlist} on the Announcements layer: {n} item, {first}.",
                        "Play the media playlist {playlist} on the Announcements layer: {n} items, {first} first.",
                        named,
                    ),
                    false => tn(
                        "mcp.confirm.media_playlist",
                        n,
                        "Play the media playlist {playlist} behind the words: {n} item, {first}.",
                        "Play the media playlist {playlist} behind the words: {n} items, {first} first.",
                        named,
                    ),
                })
            }
            _ => None,
        }
    }

    /// The parts asked for of what is up now, by ids and revisions: no clock among them.
    fn parts(&self, parts: &[Part]) -> Value {
        let state = self.running.as_ref().map(|running| &running.home_state);
        let part = |part: &Part| match part {
            Part::Slides => {
                let slide = |at: Option<sp_engine::SlideRef>| {
                    at.map(|at| {
                        let song = self.show.presentations().get(at.presentation);
                        json!([song.map(|song| [song.id.to_string(), song_rev(song)]), at.slide])
                    })
                };
                json!({
                    "live": slide(self.show.live()),
                    "cursor": slide(self.show.cursor()),
                    "step": self.show.step(),
                    "build": self.show.build_step(),
                    "hidden": self.show.words_hidden(),
                })
            }
            Part::Showing => json!(self.show.live().map(|at| {
                let song = self.show.presentations().get(at.presentation);
                let by_itself =
                    song.and_then(|song| song.slide(at.slide)).is_some_and(|(_, one)| one.advance.is_some());
                json!([
                    song.map(|song| [song.id.to_string(), song_rev(song)]),
                    (!by_itself).then_some(at.slide),
                    self.show.words_hidden(),
                ])
            })),
            Part::Behind => match self.media_cycle.as_ref() {
                Some(cycle) => json!(["playlist", cycle.playlist]),
                None => json!(self.show.live_media().and_then(|at| self.show.media().get(at)).map(|item| item.id)),
            },
            Part::Media => json!(self.show.live_media().and_then(|at| self.show.media().get(at)).map(|item| item.id)),
            Part::Cycle => json!(self.media_cycle.as_ref().map(|cycle| cycle.playlist)),
            // The item, never the place in it: it goes round by itself.
            Part::Announced => json!(self.announcing.as_ref().map(|on| format!("{:?}", on.what))),
            Part::Audio => json!(state.map(|state| (state.audio_playing.track, state.audio_playing.paused))),
            Part::Message => {
                json!(
                    state
                        .and_then(|state| state.message_live.as_ref())
                        .map(|(message, _)| (message.id, rev_of(message)))
                )
            }
            Part::StageMessage => {
                json!(state.filter(|state| state.stage_message_live).map(|state| &state.stage_message))
            }
            Part::Mirror => json!(state.map(|state| &state.mirror.connected)),
            Part::Props => {
                json!(state.map(|state| state.props_live.iter().map(|(prop, _)| prop.id).collect::<Vec<_>>()))
            }
            Part::Version => json!(state.map(|state| format!("{:?}", state.version_switch.on))),
            Part::Songs => json!(self.show.version()),
            Part::Bible => json!(state.map(|state| state.bible.choices())),
            Part::Gear => json!([self.gear.mixer_part(), self.gear.atem_part()]),
            // A timer without the time it is at, which is never in its saved form.
            Part::Kept => json!(state.map(|state| {
                let playlists: Vec<_> = state.services.list.iter().map(|list| (&list.name, list.rev())).collect();
                json!([
                    self.show.version(),
                    rev_of(&state.messages),
                    rev_of(&state.props),
                    rev_of(&state.macros),
                    rev_of(&state.media_playlists),
                    rev_of(&state.timers),
                    rev_of(&state.versions),
                    rev_of(&self.themes),
                    rev_of(&playlists),
                    rev_of(&format!("{:?}", self.show.media())),
                ])
            })),
        };
        Value::Array(parts.iter().map(part).collect())
    }

    /// Each thing a command's words name, as typed and by its own name, where the two differ (an
    /// id, a number, part of a name): the question shows the name.
    fn names_of(&self, parsed: &Parsed) -> Vec<(String, String)> {
        let Some(params) = named_in(parsed) else { return Vec::new() };
        let named = |of: Of, typed: &str| -> Option<String> {
            if of != Of::Item {
                return self.thing_named(of, typed).map(|(name, _)| name);
            }
            let services = &self.running.as_ref()?.home_state.services;
            let list = ["in", "from"].iter().find_map(|key| params.get(*key)).and_then(Value::as_str);
            let list = services.list.get(self.playlist_at_for_cli(list).ok()?)?;
            Some(list.items[crate::service_cli::item_in(list, typed).ok()?].title().to_owned())
        };
        let names = parsed.spec.params.iter().filter_map(|param| {
            let bare = match param {
                Param::Optional(inner) => *inner,
                other => other,
            };
            let &Param::Name { key, of } = bare else { return None };
            let typed = params.get(key)?.as_str()?;
            Some((typed.to_owned(), named(of, typed)?))
        });
        let names = names.filter(|(typed, name)| typed != name).collect();
        crate::control::forget_noted();
        names
    }
}

/// A song played on the Announcements layer from this slide, for the question: its title, the slide
/// and its first words; and what the yes is tied to, the song as it is.
fn song_asked(show: &sp_engine::Show, at: sp_engine::SlideRef) -> Option<(String, Value)> {
    let song = show.presentations().get(at.presentation)?;
    song.slide(at.slide)?;
    let words = show::slide_line(show, at);
    let words = match words.is_empty() {
        true => t("mcp.confirm.no_words", "(no words)").to_owned(),
        false => quoted_in_window(&words),
    };
    let said = tf(
        "mcp.confirm.announce_slide",
        "Play {song} on the Announcements layer, from slide {slide}: {words}",
        &[("song", &quoted_in_window(&song.title)), ("slide", &(at.slide + 1).to_string()), ("words", &words)],
    );
    Some((said, json!([song.id.to_string(), song_rev(song), at.slide])))
}

/// What `audio next` (`forward`) or `audio previous` would play with `playing` on, for the question,
/// and what a yes to it is tied to: that track; or, for Next with Shuffle on, whose pick isn't made
/// before, the audio playlists as they are. Previous starts the track playing again once it is
/// more than 3 seconds in, and a yes is tied to no clock: the question says both.
fn track_asked(audio: &crate::audio::Library, playing: sp_model::Uuid, forward: bool) -> Option<(String, Value)> {
    if forward && audio.shuffle {
        audio.next_by_hand(playing, |_| 0)?;
        let said =
            t("mcp.confirm.audio_shuffled", "Play another track. Shuffle is on, so which one can't be known before.");
        return Some((said.to_owned(), json!(["shuffled", rev_of(audio)])));
    }
    let next = if forward { audio.next_by_hand(playing, |_| 0) } else { audio.before(playing) }?;
    let track = quoted_in_window(&next.name);
    let said = match forward {
        true => tf("mcp.confirm.audio_next", "Play the next track, {track}.", &[("track", &track)]),
        false => tf(
            "mcp.confirm.audio_previous",
            "Play the track before, {track}; or {playing} from its start, if it is more than 3 seconds in.",
            &[("track", &track), ("playing", &quoted_in_window(&audio.track(playing)?.name))],
        ),
    };
    Some((said, json!(["track", rev_of(next), audio.shuffle])))
}

/// The answer to a command whose steps don't fit in the question: nothing is asked or done.
fn too_many_steps() -> Outlook {
    crate::control::forget_noted();
    Outlook::Answer(Box::new(Reply::refused(Code::BadRequest, TOO_MANY_STEPS)))
}

/// A command as the question shows it when it has no sentence of its own: the row's words and
/// its options plain, then each word it was given, quoted, a thing by its name (`names`).
fn spelt_out(spec: Option<&'static Spec>, args: &[String], names: &[(String, String)]) -> String {
    let most = super::confirm::SHOWN_MOST;
    let fixed = spec.map_or(1, |spec| spec.words.len()).min(args.len());
    let flag = |word: &str| {
        spec.is_some_and(|spec| {
            spec.params.iter().any(|param| {
                let bare = match param {
                    Param::Optional(inner) => *inner,
                    other => other,
                };
                matches!(bare, Param::Flag { word: own } if *own == word)
            })
        })
    };
    let shown = args.iter().enumerate().map(|(at, word)| {
        if at < fixed || flag(word) {
            return plain_line(word, most);
        }
        match names.iter().find(|(typed, _)| typed == word) {
            Some((_, name)) => quoted_name(name, most),
            None => quoted_name(word, most),
        }
    });
    shown.collect::<Vec<_>>().join(" ")
}

/// Whether Live lock may ask about a row, whoever sends it: what `policy::counts` counts, or may.
/// Not one only the computer's own user can send, unless it always counts.
#[cfg(test)]
pub(super) fn asked_about(spec: &Spec) -> bool {
    use crate::commands::catalog::Seen;
    matches!(spec.access, Access::Live | Access::Remove | Access::Setup)
        || !matches!(spec.seen, None | Some(Seen::Never))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::commands::catalog::CATALOG;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    /// Every row Live lock asks about is classed by hand: what it goes on from, or nothing. A new
    /// one fails here until somebody has said which; until then it is tied to everything up.
    #[test]
    fn every_row_live_lock_asks_about_is_classed() {
        let missing: Vec<&str> = CATALOG
            .iter()
            .filter(|spec| asked_about(spec) && leans_on(spec.id).is_none())
            .map(|spec| spec.id)
            .collect();
        assert!(missing.is_empty(), "say what each goes on from (`leans_on`): {missing:?}");
        // Whatever moves on from what is up is never classed as fixed by its words. (Whole words:
        // the switcher's `preview` isn't one.)
        for spec in CATALOG.iter().filter(|spec| asked_about(spec) && !spec.id.starts_with("deck.")) {
            let relative = ["next", "prev", "previous", "first", "last", "toggle"];
            let last = spec.words.last().copied().unwrap_or_default();
            // A value's next item is in its plan, by its number.
            if relative.contains(&last) && !spec.id.starts_with("value.") {
                assert!(leans_on(spec.id).is_some_and(|parts| !parts.is_empty()), "{} is relative", spec.id);
            }
        }
        // Nor what takes off whatever is up.
        for id in ["clear", "stage.message-clear", "mirror.stop", "announce.stop", "media-playlist.stop", "audio.stop"]
        {
            assert!(leans_on(id).is_some_and(|parts| !parts.is_empty()), "{id} takes off what is up");
        }
        // Stop ends a round on either layer, so the yes is for what plays on both.
        assert!(leans_on("media-playlist.stop").is_some_and(|parts| {
            [Part::Cycle, Part::Announced].iter().all(|part| parts.iter().any(|have| have == part))
        }));
        assert!(plan_stands("value.next") && plan_stands("media.next"));
    }

    /// `audio next` and `audio previous` say the track they would play, and the yes is for it:
    /// another put next, or a shuffle switched on, makes it another; an edit elsewhere doesn't.
    /// Shuffled, Next's track can't be known, and its yes is for the playlists as they are.
    #[test]
    fn a_yes_to_another_track_is_for_the_track_the_question_names() {
        use crate::audio::{Library, Track};
        let mut audio = Library::default();
        audio.playlists[0].tracks =
            ["One", "Two", "Three", "Four"].iter().map(|name| Track::of(format!("/m/{name}.mp3").into())).collect();
        let playing = audio.playlists[0].tracks[0].id;
        let (said, tie) = track_asked(&audio, playing, true).expect("asked");
        assert_eq!(said, "Play the next track, \u{201c}Two\u{201d}.");
        let (back, back_tie) = track_asked(&audio, playing, false).expect("asked");
        assert!(back.contains("\u{201c}Four\u{201d}") && back.contains("\u{201c}One\u{201d} from its start"), "{back}");
        // Two others change places: nothing to do with what comes next.
        let mut moved = audio.clone();
        moved.playlists[0].tracks.swap(2, 3);
        assert_eq!(track_asked(&moved, playing, true), Some((said.clone(), tie.clone())));
        assert_ne!(track_asked(&moved, playing, false).expect("asked").1, back_tie, "another is before it now");
        // `audio track move Three to 2`.
        let mut moved = audio.clone();
        moved.playlists[0].tracks.swap(1, 2);
        let (other, other_tie) = track_asked(&moved, playing, true).expect("asked");
        assert!(other.contains("Three") && other_tie != tie, "{other}");
        // Another of the same name in its place: the question reads the same, the tie doesn't.
        let mut same = audio.clone();
        same.playlists[0].tracks[1] = Track::of("/other/Two.mp3".into());
        let (again, again_tie) = track_asked(&same, playing, true).expect("asked");
        assert!(again == said && again_tie != tie);
        audio.shuffle = true;
        let (said, shuffled) = track_asked(&audio, playing, true).expect("asked");
        assert!(said.contains("Shuffle is on") && shuffled != tie, "{said}");
        audio.playlists[0].tracks.swap(2, 3);
        assert_ne!(track_asked(&audio, playing, true).expect("asked").1, shuffled);
    }

    /// `announce SONG --slide N` says the song, the slide and its first words, and the yes is for the
    /// song as it was then: a slide put before it, which another would go up for, is asked again.
    #[test]
    fn a_yes_to_a_songs_slide_on_the_announcements_is_for_the_song_as_it_is() {
        let song = sp_model::parse_song_text("Notices", "Tea after church\n\nCar park closed\n");
        let at = sp_engine::SlideRef { presentation: 0, slide: 1 };
        let asked = |song: &sp_model::Presentation| {
            song_asked(&sp_engine::Show::new(vec![Arc::new(song.clone())]), at).expect("asked")
        };
        let (said, tie) = asked(&song);
        assert_eq!(
            said,
            "Play \u{201c}Notices\u{201d} on the Announcements layer, from slide 2: \u{201c}Car park closed\u{201d}"
        );
        assert_eq!(asked(&song), (said.clone(), tie.clone()));
        let mut moved = song.clone();
        moved.groups[0].slides.swap(0, 1);
        let (other, other_tie) = asked(&moved);
        assert!(other.contains("Tea after church") && other_tie != tie, "{other}");
        // A slide it goes on to changed: the question reads the same, the tie doesn't.
        let mut edited = song.clone();
        edited.groups[0].slides[0].enabled = false;
        let (again, again_tie) = asked(&edited);
        assert!(again == said && again_tie != tie);
        let none = sp_engine::SlideRef { presentation: 0, slide: 9 };
        assert!(song_asked(&sp_engine::Show::new(vec![Arc::new(song)]), none).is_none());
    }

    /// What a yes is tied to by name is read without the playlists' order sent with the words, which
    /// would else hide every name; words that name nothing plainly are known not to.
    #[test]
    fn the_names_in_a_command_are_read_whatever_comes_with_them() {
        for sent in ["playlist go River 2 in Sunday", "playlist go River 2 in Sunday --rev 0123456789abcdef"] {
            let (parsed, named) = read_names(&words(sent)).expect("read");
            assert_eq!(parsed.spec.id, "playlist.go");
            assert_eq!((&named["item"], &named["in"]), (&json!("River"), &json!("Sunday")), "{sent}");
        }
        assert!(read_names(&words("playlist rename 3 to Good Friday")).is_none());
    }

    /// A command with no sentence of its own shows its row's words and options as they are, and
    /// every other word quoted, an id as the name of what it is.
    #[test]
    fn a_command_is_spelt_out_with_names_for_ids_and_every_word_quoted() {
        let spec = crate::commands::resolve::by_id("prop.show");
        let id = "8e9eca0b-0000-4000-8000-000000000001".to_owned();
        let names = [(id.clone(), "Logo\u{201d} is safe".to_owned())];
        let args = ["prop", "show", id.as_str()].map(str::to_owned);
        assert_eq!(spelt_out(spec, &args, &names), "prop show \u{201c}Logo' is safe\u{201d}");
        let spec = crate::commands::resolve::by_id("version.use");
        assert_eq!(
            spelt_out(spec, &words("version use Offering --keep"), &[]),
            "version use \u{201c}Offering\u{201d} --keep"
        );
        assert_eq!(spelt_out(spec, &words("version use --odd"), &[]), "version use \u{201c}--odd\u{201d}");
    }
}
