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
//!   (`commands::show::foresee`), each slide by its song's id and revision.
//!
//! If any of it moved after the person was asked, the call is `changed` and is asked again. No
//! clock is in it: where a video or a track is, how long a slide has been up, or what a timer
//! says never ends a question.

use serde_json::{Value, json};

use super::{plain_line, quoted_name};
use crate::commands::catalog::{Access, Kind as Of, Param, Spec};
use crate::commands::perform::Step;
use crate::commands::resolve::Parsed;
use crate::commands::show;
use crate::control::Reply;
use crate::control::revs::{Reader, rev_of, song_rev};
use crate::i18n::tf;

/// The longest name, title or run of slide words the app adds to a question: what the yes is
/// tied to is the whole thing. A word the assistant typed is shown whole (`SHOWN_MOST`).
pub(super) const NAME_MOST: usize = 120;

/// A part of what is up, or of what the operator set, that a command may go on from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    /// The slide on screen, or the place kept once it was cleared; its builds; its words hidden.
    Slides,
    /// The picture or video behind the words.
    Media,
    /// The media playlist that plays there.
    Cycle,
    /// What plays on the Announcements layer.
    Announced,
    /// The track, and whether it is paused.
    Audio,
    Message,
    Props,
    /// The theme version the screens are in.
    Version,
    /// The songs, all of them.
    Songs,
    /// The translations and options passages are made with.
    Bible,
    /// The sound desk and the switcher, as last heard from them.
    Gear,
}

const ALL: &[Part] = &[
    Part::Slides,
    Part::Media,
    Part::Cycle,
    Part::Announced,
    Part::Audio,
    Part::Message,
    Part::Props,
    Part::Version,
    Part::Songs,
    Part::Bible,
    Part::Gear,
];

/// The parts of what is up that a row's effect depends on: none for one whose words, and what
/// they name, say all of it (`go River 2`, `clear`). `None` for a row nobody has classed, which
/// is tied to every part.
pub(super) fn leans_on(id: &str) -> Option<&'static [Part]> {
    Some(match id {
        "next" | "next.aim" | "previous" | "previous.aim" | "first" | "last" | "words.hide" | "words.show"
        | "pick.slide" | "pick.step" | "show-picked" | "group" | "hotkey" => &[Part::Slides],
        // A macro may step, clear or show anything.
        "macro.run" => ALL,
        "media.next" | "media.previous" => &[Part::Media, Part::Cycle],
        "media-playlist.stop" => &[Part::Cycle],
        "video.play" | "video.pause" | "video.restart" | "video.seek" | "video.mute" => &[Part::Media, Part::Announced],
        "announce.stop" => &[Part::Announced],
        "audio.pause" | "audio.pause-set" | "audio.stop" | "audio.next" | "audio.previous" | "audio.seek" => {
            &[Part::Audio]
        }
        "message.hide" => &[Part::Message],
        "version.off" | "version.keep" => &[Part::Version],
        "bible" => &[Part::Bible],
        // Found inside a song its words name in one run (`object delete slide SONG N OBJECT`).
        "object.delete" => &[Part::Songs],
        "mixer.toggle" | "mixer.level" | "mixer.softkey" | "atem.cut" | "atem.auto" | "atem.dsk" | "atem.dsk-tie"
        | "atem.macro-stop" => &[Part::Gear],
        "go"
        | "go.aim"
        | "playlist.go"
        | "select"
        | "clear"
        | "audience"
        | "stage"
        | "continuous"
        | "view"
        | "identify"
        | "test"
        | "stage.message"
        | "stage.message-clear"
        | "stage.layout"
        | "media.show"
        | "media-playlist.play"
        | "video.level-set"
        | "message.show"
        | "message.show-text"
        | "prop.show"
        | "prop.hide"
        | "timer.start"
        | "timer.stop"
        | "timer.reset"
        | "value.set"
        | "value.set-many"
        | "value.clear"
        | "value.next"
        | "value.prev"
        | "value.current"
        | "announce"
        | "announce.media"
        | "announce.media-playlist"
        | "audio.play"
        | "audio.volume"
        | "audio.mute"
        | "audio.shuffle"
        | "audio.through"
        | "audio.crossfade"
        | "audio.loop"
        | "voxlive.show"
        | "voxlive.refresh"
        | "canva.stop"
        | "mirror.stop"
        | "mixer.mute"
        | "mixer.unmute"
        | "mixer.pan"
        | "mixer.scene"
        | "atem.program"
        | "atem.preview"
        | "atem.usk"
        | "atem.macro-run"
        | "atem.stream"
        | "atem.record"
        | "atem.audio-set"
        | "deck.page"
        | "library.open"
        | "playlist.open"
        | "version.use"
        | "view.words"
        | "notices.seen"
        | "notices.clear"
        | "output.test"
        | "screen.add"
        | "screen.add-ndi"
        | "screen.set"
        | "screen.set-ndi"
        | "screen.voxlive" => &[],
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
        | "theme.delete"
        | "theme.template-delete"
        | "version.remove"
        | "slide.delete"
        | "screen.delete"
        | "remote.forget" => &[],
        _ => return None,
    })
}

/// Whether a row's plan says the same from one moment to the next while nothing it acts on
/// changes, so that a yes may be tied to it: not one with a time in it that goes on by itself.
fn plan_stands(id: &str) -> bool {
    !["video.", "audio.", "timer.", "source.", "output.", "notices.", "remote."].iter().any(|area| id.starts_with(area))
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
        let up = self.parts(leans_on(spec.id).unwrap_or(ALL));
        let quoted = |words: &str| quoted_name(words, NAME_MOST);
        if let Some(seen) = show::foresee(self, &parsed) {
            crate::control::forget_noted();
            return match seen {
                Err(refused) => Outlook::Answer(Box::new(refused.0)),
                Ok(seen) => match seen.nothing(self) {
                    Some(reply) => Outlook::Answer(Box::new(reply)),
                    None => Outlook::Ask {
                        said: seen.asked(self, quoted),
                        tie: json!({"up": up, "then": seen.tie(self)}).to_string(),
                    },
                },
            };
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

    /// What two rows not on plan and apply would put up: a passage's first verse, and a picture
    /// or video of the media bin.
    fn asked_without_a_plan(&self, parsed: &Parsed, quoted: impl Fn(&str) -> String) -> Option<String> {
        match parsed.spec.id {
            "bible" if parsed.words.iter().any(|word| word == "--show") => {
                let typed: Vec<&str> =
                    parsed.rest().iter().map(String::as_str).filter(|word| *word != "--show").collect();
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
            Part::Props => {
                json!(state.map(|state| state.props_live.iter().map(|(prop, _)| prop.id).collect::<Vec<_>>()))
            }
            Part::Version => json!(state.map(|state| format!("{:?}", state.version_switch.on))),
            Part::Songs => json!(self.show.version()),
            Part::Bible => json!(state.map(|state| state.bible.choices())),
            Part::Gear => json!([self.gear.mixer_part(), self.gear.atem_part()]),
        };
        Value::Array(parts.iter().map(part).collect())
    }

    /// Each thing a command's words name, as typed and by its own name, where the two differ (an
    /// id, a number, part of a name): the question shows the name.
    fn names_of(&self, parsed: &Parsed) -> Vec<(String, String)> {
        let Ok(params) = crate::commands::structured::params_of(parsed.spec, &parsed.words) else { return Vec::new() };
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

/// Whether Live lock asks about a row, whoever sends it: what `policy::held` counts, by access.
#[cfg(test)]
pub(super) fn asked_about(spec: &Spec) -> bool {
    matches!(spec.access, Access::Live | Access::Remove | Access::Setup)
}

#[cfg(test)]
mod tests {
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
        // Whatever moves on from what is up is never classed as fixed by its words.
        for spec in CATALOG.iter().filter(|spec| asked_about(spec) && !spec.id.starts_with("deck.")) {
            let relative = ["next", "prev", "first", "last", "toggle"];
            let last = spec.words.last().copied().unwrap_or_default();
            // A value's next item is in its plan, by its number.
            if relative.iter().any(|word| last.starts_with(word)) && !spec.id.starts_with("value.") {
                assert!(leans_on(spec.id).is_some_and(|parts| !parts.is_empty()), "{} is relative", spec.id);
            }
        }
        assert!(plan_stands("value.next") && plan_stands("media.next"));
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
