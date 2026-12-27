//! The slide rows on plan and apply (`commands::perform`): a song's slides changed from the
//! command line, `slide text|style|frame|add|delete|duplicate|move|group|label|notes|enable|
//! disable|checked|hotkey|transition|go-next|template|media|macro|timer|web|link …`, and Edit Words
//! opened on a song, `view words [SONG]`.
//!
//! Each plan reads its words as their handler always did, finds what they name with the same
//! refusals in the same order, and works out the song as it would be. It changes nothing: the
//! song is found as the app has it, never read again from its file. Carrying it out checks first
//! that the song is as it was found, and refuses it (`changed`) if not. Then, as finding a song by
//! its name always did, a song whose file changed outside the app is read again, and the change is
//! worked out once more from what was read; otherwise the plan's own song is put in place. A
//! change to a slide's objects (`slide text|style|frame|link`: their words, look, place or what
//! live values change on them) is put as the Edit view puts its changes, so a slide of it on
//! screen changes there only with Live Edit on; any other as the window's own change to a song's
//! slides, shown at once. Either way it can be undone and is saved, with the reply the command
//! always gave.
//!
//! What a plan reads and changes besides its words it reaches through a [`Desk`]: the app, or a
//! test's bench, as no test can start the app's windows.

use std::sync::Arc;

use serde_json::{Value, json};
use sp_engine::Show;
use sp_model::{ObjectKind, Presentation, ShowAction, Slide, Theme, Transition, Uuid};

use super::codes::Code;
use super::ids::{Pick, find as find_by_id};
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::control::{Reply, find_media, no_such_slide};
use crate::home::HomeState;
use crate::i18n::{tf, tn};
use crate::put_song::{Change as SongChange, Kind, Who};
use crate::service_cli::{
    parse_transition, several_slides, show_web_page, slide_web_address, slide_web_refused, slides_copied,
    slides_deleted, slides_moved, slides_moving, transition_words,
};
use crate::slide_cli::{
    LINK_WORDS, Link, apply_settings, find_object, find_object_if_there, follows, link_words, object_name, set_frame,
    slide_by_id, slide_number, style_words, take_chars,
};

/// The slide rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// What a slide plan reads and changes besides its words, each found or made as its own command
/// finds or makes it.
pub(crate) trait Desk {
    /// The playlists, macros, timers and what the window keeps beside them; none before the app
    /// is ready.
    fn state(&self) -> Option<&HomeState>;
    fn show(&self) -> &Show;
    /// A song by its name, number or id, as the app has it (`App::find_song_as_is`).
    fn found(&self, typed: &str) -> Result<usize, String>;
    /// The theme the song at `at` is drawn with (`App::theme_of`).
    fn theme(&self, at: usize) -> Arc<Theme>;
    /// Reads a song's file again when it changed outside the app, as finding it by its name does
    /// (`App::find_song`): whether it was read again.
    fn read_again(&mut self, at: usize) -> bool;
    /// A song whose slides changed put in its place as the window's own change to them is
    /// (`put_song::Kind::Slides`): undone in one step, saved, and on the screens at once. Refused
    /// when it would take away what is being edited at the computer.
    fn put(&mut self, at: usize, song: Presentation) -> Result<(), String>;
    /// A song whose slides' objects changed put in its place as the Edit view puts its changes
    /// (`put_song::Kind::Objects`): a slide of it on screen changes there only with Live Edit
    /// on. Whether the screens show the change now. Refused as `put` is.
    fn put_edited(&mut self, at: usize, song: Presentation) -> Result<bool, String>;
    /// Edit Words opened on the song at `at`, its words as song text being `text`.
    fn open_words(&mut self, at: usize, text: String);
}

impl Desk for crate::App {
    fn state(&self) -> Option<&HomeState> {
        self.running.as_ref().map(|running| &running.home_state)
    }

    fn show(&self) -> &Show {
        &self.show
    }

    fn found(&self, typed: &str) -> Result<usize, String> {
        self.find_song_as_is(typed)
    }

    fn theme(&self, at: usize) -> Arc<Theme> {
        self.theme_of(at).clone()
    }

    fn read_again(&mut self, at: usize) -> bool {
        self.freshen(at, false)
    }

    fn put(&mut self, at: usize, song: Presentation) -> Result<(), String> {
        self.put_song(&SongChange::new(at, song, Kind::Slides), Who::Command).map(drop)
    }

    fn put_edited(&mut self, at: usize, song: Presentation) -> Result<bool, String> {
        self.put_song(&SongChange::new(at, song, Kind::Objects), Who::Command)
    }

    fn open_words(&mut self, at: usize, text: String) {
        // Testing aid: SOFTPRESENTER_WORDS_TYPED=<words> puts these after the song's words, as
        // if typed there, to try what keeps words typed and never finished with Done.
        let typed = crate::testing_aids::var("SOFTPRESENTER_WORDS_TYPED");
        self.with_state(|state| opened_words(state, at, text, typed));
    }
}

/// Edit Words opened on the song at `at`: words being typed for another song are left first
/// (`leave_words`), and words left for this one come back; words being typed for this one stay.
/// `typed` is put after them, as if typed there.
fn opened_words(state: &mut HomeState, at: usize, text: String, typed: Option<String>) {
    state.open_words(at, || text);
    if let (Some(typed), Some((_, words))) = (typed, state.reflow.as_mut()) {
        words.push_str(&typed);
    }
}

/// A slide row's plan: its change, and the song it was found against (its place among the
/// presentations, and the version found).
#[derive(Clone, Debug)]
pub struct Planned {
    change: Change,
    at: usize,
    song: Arc<Presentation>,
}

/// What a slide row changes, all of it found.
#[derive(Clone, Debug)]
enum Change {
    /// The song's slides changed, worked out (`built`) from what was asked (`edit`), which is
    /// worked out again from the song as read again.
    Slides { edit: Edit, built: Box<Built> },
    /// Edit Words opened on the song: `named` when the words name it (it is read again first if
    /// its file changed outside the app), else the song shown in the window; and the words it
    /// opens with.
    Words { named: bool, opens: Opens },
}

/// The words Edit Words opens with on a song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opens {
    /// Its own, as song text.
    Own,
    /// Words being typed there for it now, which stay.
    Typing,
    /// Words typed for it before and left there, which come back.
    Left,
}

/// What a slide row asks for, as typed and found before the song's slides are looked at, so it
/// can be worked out again from the song as it is when carried out.
#[derive(Clone, Debug)]
enum Edit {
    /// `slide text SONG N [OBJECT] WORDS`: the words with their line breaks.
    Text { number: String, object: Option<String>, words: String },
    /// `slide style SONG N|all [OBJECT] key=value… [--chars FROM-TO]`: the words after the slide,
    /// `--chars` taken out.
    Style { which: String, rest: Vec<String>, chars: Option<(usize, usize)> },
    /// `slide frame SONG N|all OBJECT x=… y=… w=… h=… | reset`.
    Frame { number: String, object: String, settings: Vec<String> },
    /// `slide add SONG [after N] [group NAME] WORDS|--blank|--media ITEM`.
    Add { after: Option<usize>, group: Option<String>, made: Made },
    /// `slide link SONG N|all OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH |
    /// off [WHAT]`: what live values change on an object.
    Link { number: String, object: String, link: Link },
    /// Several slides (`1,3,5`, `2-4`, `#ID`s) deleted, copied or moved together.
    Several { picks: Vec<Pick>, how: Many },
    /// One slide, by its number or id, and the words after it (`--yes` left out).
    One { number: String, value: String, how: One },
    /// `slide template SONG N TEMPLATE|auto`: the template by its name as typed, found in the
    /// theme the song has when the change is worked out.
    Template { number: String, wanted: String },
    /// `slide transition SONG N KIND [SECONDS] | none`: a direction left out is the one the slide
    /// or its song has when the change is worked out.
    Transition { number: String, kind: Vec<String> },
}

/// What a new slide holds.
#[derive(Clone, Debug)]
enum Made {
    /// Words, `\n` a new line.
    Words(String),
    /// Nothing: laid out like the one before it.
    Blank,
    /// A media bin item, as Add to … as a Slide makes its slide.
    Media { slide: Box<Slide>, name: String },
}

/// What is done to several slides at once.
#[derive(Clone, Copy, Debug)]
enum Many {
    Delete,
    Duplicate,
    /// To this place, from 1.
    Move(usize),
}

/// What is done to one slide.
#[derive(Clone, Debug)]
enum One {
    Delete,
    Duplicate,
    /// To this place, from 1.
    Move(usize),
    Group,
    Label,
    Notes,
    /// On (shown) or off (passed over).
    Enable(bool),
    Checked,
    Hotkey,
    GoNext,
    Transition(Option<Transition>),
    /// A template of the song's theme (its id and name), or the one that suits it.
    Template(Option<(Uuid, String)>),
    /// A media bin item (its id and name), or none.
    Media(Option<(Uuid, String)>),
    /// A macro or a timer (its id and name), or none; `off` takes that one off.
    Runs {
        a_macro: bool,
        one: Option<(Uuid, String)>,
        off: bool,
    },
    /// A web page's address, or none (`off`); `label` is how a paid one is named.
    Web {
        off: bool,
        address: String,
        label: Option<String>,
    },
}

/// A change worked out from a song as it is: the song as it would be, how it is put, what a
/// person is told it would do, and the reply once made.
#[derive(Clone, Debug)]
struct Built {
    /// The song as it would be; `None` when nothing is put (slides moved to where they are).
    after: Option<Arc<Presentation>>,
    /// Put as the Edit view puts a change to a slide's objects, following Live Edit.
    edited: bool,
    /// The slides whose objects change, for one of them on screen.
    touched: Vec<usize>,
    /// What the reply names itself in `data.changed`, before the song: each slide deleted, copied
    /// or moved, with its song.
    things: Vec<Value>,
    /// What the screens do once it is put, while a slide of the song is on screen.
    screens: Option<Screens>,
    words: String,
    /// The details of the change for a program (`Plan::data`).
    data: Value,
    text: String,
}

/// What the screens do once a change to a song with a slide on screen is put.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Screens {
    /// They show it at once.
    Now,
    /// They keep the slide as it was until it is next shown (Live Edit is off).
    WhenShown,
    /// The slide on screen goes: the song doesn't have it any more.
    TakenOff,
}

impl Screens {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Screens::Now => "now",
            Screens::WhenShown => "when_shown",
            Screens::TakenOff => "taken_off",
        }
    }

    pub(crate) fn said(self) -> String {
        match self {
            Screens::Now => {
                crate::i18n::t("control.plan.slide.screens_now", "It is on the screens, which show the change at once.")
            }
            Screens::WhenShown => crate::i18n::t(
                "control.plan.slide.screens_when_shown",
                "It is on the screens, which show the change when the slide is next shown (Live Edit is off).",
            ),
            Screens::TakenOff => crate::i18n::t(
                "control.plan.slide.screens_taken_off",
                "The slide on the screens comes off: the song doesn't have it any more.",
            ),
        }
        .to_owned()
    }
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        let title = &self.song.title;
        match &self.change {
            Change::Slides { built, .. } => built.words.clone(),
            Change::Words { opens, .. } => {
                let mut words = tf("control.plan.view.words", "Open Edit Words on {song}.", &[("song", title)]);
                let more = match opens {
                    Opens::Own => None,
                    Opens::Typing => {
                        Some(crate::i18n::t("control.plan.view.words_typing", "The words being typed for it stay."))
                    }
                    Opens::Left => {
                        Some(crate::i18n::t("control.plan.view.words_left", "The words left typed for it come back."))
                    }
                };
                if let Some(more) = more {
                    words.push(' ');
                    words.push_str(more);
                }
                words
            }
        }
    }

    /// The same for a program: the song it acts on (its id, title and revision as found), and
    /// details of the change: the slides it changes, what it sets, and what the screens do
    /// (`on_screen`: `now`, `when_shown`, `taken_off`, or null). What it would make, change or
    /// remove is [`Planned::changed`].
    pub fn data(&self) -> Value {
        let song = &self.song;
        let mut data =
            json!({"song": {"id": song.id.to_string(), "title": song.title, "rev": crate::control::song_rev(song)}});
        match &self.change {
            Change::Slides { built, .. } => {
                if let (Some(fields), Some(more)) = (data.as_object_mut(), built.data.as_object()) {
                    fields.extend(more.clone());
                }
                data["on_screen"] = json!(built.screens.map(Screens::word));
            }
            Change::Words { opens, .. } => {
                data["opens"] = json!(match opens {
                    Opens::Own => "own",
                    Opens::Typing => "typing",
                    Opens::Left => "left",
                });
            }
        }
        data
    }

    /// What it would make, change or remove, as the real call's reply names it in
    /// `data.changed`: each slide deleted, copied or moved, then the song changed with the
    /// revision it would have. A slide or group it makes gets its id only as it is made, so a
    /// slide copied is named without its id, and its song without the revision, which only the
    /// real call knows. A change that leaves the song as it is doesn't name it (slides moved to
    /// where they are), nor does Edit Words opened. A slide's change leaves its song's title as it is, so no
    /// playlist changes.
    pub(crate) fn changed(&self) -> Vec<Value> {
        let Change::Slides { built, .. } = &self.change else { return Vec::new() };
        let Some(after) = &built.after else { return Vec::new() };
        let mut changed: Vec<Value> = built
            .things
            .iter()
            .map(|thing| {
                let mut thing = thing.clone();
                if thing["made"] == true
                    && let Some(fields) = thing.as_object_mut()
                {
                    fields.remove("id");
                }
                thing
            })
            .collect();
        if **after == *self.song {
            return changed;
        }
        let mut song = json!({"kind": "song", "id": after.id.to_string(), "title": after.title});
        if !mints(&self.song, after) {
            song["rev"] = json!(crate::control::song_rev(after));
        }
        changed.push(song);
        changed
    }
}

/// Whether a song as changed has a group, slide or object the song as found hasn't: one made,
/// with an id of its own made as it is.
fn mints(found: &Presentation, after: &Presentation) -> bool {
    let ids = |song: &Presentation| {
        let mut ids = std::collections::HashSet::new();
        for group in &song.groups {
            ids.insert(group.id);
            for slide in &group.slides {
                ids.insert(slide.id);
                ids.extend(slide.objects.iter().map(|object| object.id));
            }
        }
        ids.extend(song.arrangements.iter().map(|arrangement| arrangement.id));
        ids
    };
    !ids(after).is_subset(&ids(found))
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let command = parsed.spec.words.first().copied().unwrap_or("slide");
    plan_on(app, parsed)
        .map(|planned| Plan { id: parsed.spec.id, step: Step::Slides(planned) })
        .map_err(|text| Refusal::of(text, command))
}

/// The plan of a slide row's words, with the songs as `desk` has them.
pub(crate) fn plan_on(desk: &impl Desk, parsed: &Parsed) -> Result<Planned, String> {
    let words = parsed.rest();
    if parsed.spec.id == "view.words" {
        return words_opened(desk, &words.join(" "));
    }
    let (at, edit) = edit_of(desk, parsed.spec.id, words)?;
    let song = desk.show().presentations().get(at).cloned().ok_or("That song is gone.")?;
    let built = Box::new(build(desk, at, &song, &edit)?);
    leaves_open_slide(desk, at, &song, &built)?;
    Ok(Planned { change: Change::Slides { edit, built }, at, song })
}

/// Refuses a change that would take away the slide open in the editor
/// (`HomeState::leaves_open_slide`).
fn leaves_open_slide(desk: &impl Desk, at: usize, now: &Presentation, built: &Built) -> Result<(), String> {
    let (Some(state), Some(after)) = (desk.state(), &built.after) else { return Ok(()) };
    state.leaves_open_slide(at, now, Some(after))
}

/// `view words [SONG]`: the song named, or the one shown in the window, and the words Edit
/// Words would open with on it.
fn words_opened(desk: &impl Desk, typed: &str) -> Result<Planned, String> {
    let named = !typed.trim().is_empty();
    let at = if named { desk.found(typed)? } else { desk.show().selected() };
    let song = desk.show().presentations().get(at).cloned().ok_or("That song is gone.")?;
    let opens = match desk.state() {
        Some(state) if state.words_left.iter().any(|left| left.song == at) => Opens::Left,
        Some(state) if state.words_wait(at) => Opens::Typing,
        _ => Opens::Own,
    };
    Ok(Planned { change: Change::Words { named, opens }, at, song })
}

/// A slide row's words read as its handler read them, up to and with the song they name: the
/// song (its place) and what is asked. Each refusal in the handler's order.
fn edit_of(desk: &impl Desk, id: &str, words: &[String]) -> Result<(usize, Edit), String> {
    Ok(match id {
        "slide.text" => {
            let usage = "slide text SONG N [OBJECT] WORDS   (\\n in WORDS starts a new line)";
            let (song, number, object, typed) = match words {
                [song, number, typed] => (song, number, None, typed),
                [song, number, object, typed] => (song, number, Some(object.clone()), typed),
                _ => return Err(usage.to_owned()),
            };
            let at = desk.found(song)?;
            let words = sp_model::decode_html_references(&typed.replace("\\n", "\n")).into_owned();
            (at, Edit::Text { number: number.clone(), object, words })
        }
        // (`slide style keys`, the settings it takes, is a row of its own, which only reads.)
        "slide.style" => {
            let [song, which, rest @ ..] = words else { return Err(STYLE_USAGE.to_owned()) };
            let (rest, chars) = take_chars(rest)?;
            if rest.is_empty() {
                return Err(STYLE_USAGE.to_owned());
            }
            (desk.found(song)?, Edit::Style { which: which.clone(), rest, chars })
        }
        "slide.frame" => {
            let [song, number, object, settings @ ..] = words else { return Err(FRAME_USAGE.to_owned()) };
            if settings.is_empty() {
                return Err(FRAME_USAGE.to_owned());
            }
            let edit = Edit::Frame { number: number.clone(), object: object.clone(), settings: settings.to_vec() };
            (desk.found(song)?, edit)
        }
        // What live values change on an object. `fields`: a text box's `{value.part}` fields show
        // the values; `picture`: a picture shows a picture value; `fill`: a shape is drawn to a
        // share of its width (a progress bar); `show-when`: the object shows only while a value
        // holds something. `off` takes one off, or all.
        "slide.link" => {
            let usage = format!("slide link SONG N|all OBJECT {LINK_WORDS}");
            let [song, number, object, what, rest @ ..] = words else { return Err(usage) };
            let link = Link::parse(what, rest, &usage)?;
            (desk.found(song)?, Edit::Link { number: number.clone(), object: object.clone(), link })
        }
        "slide.add" | "slide.add-blank" | "slide.add-media" => added(desk, words)?,
        // Several slides (`1,3,5`, `2-4`, `#ID`s) at once: one undo step.
        "slide.delete" | "slide.duplicate" => {
            let how = if id == "slide.delete" { Many::Delete } else { Many::Duplicate };
            match several_slides(words) {
                Some((song, picks)) => (desk.found(&song)?, Edit::Several { picks, how }),
                None => one_slide(desk, words, if id == "slide.delete" { One::Delete } else { One::Duplicate })?,
            }
        }
        "slide.move" => match slides_moving(words) {
            Some((song, picks, Some(target))) => (desk.found(&song)?, Edit::Several { picks, how: Many::Move(target) }),
            Some((_, _, None)) => {
                return Err("slide move SONG N to M   (N: one slide, or several: 1,3,5, 2-4, #ID…)".to_owned());
            }
            None => match words {
                [song, number, to, place] if to.eq_ignore_ascii_case("to") => {
                    let count = desk.found(song).map(|at| desk.show().presentations()[at].slide_count());
                    match (count, place.parse::<usize>()) {
                        (Ok(count), Ok(target)) if !(1..=count).contains(&target) => {
                            return Err(format!("{song} has {count} slides; there is no place {target}."));
                        }
                        (_, Err(_)) => return Err("slide move SONG N to M".to_owned()),
                        (_, Ok(target)) => one_slide(desk, &[song.clone(), number.clone()], One::Move(target))?,
                    }
                }
                _ => return Err("slide move SONG N to M".to_owned()),
            },
        },
        "slide.group" => valued(desk, words, "slide group SONG N NAME", One::Group)?,
        "slide.label" => valued(desk, words, "slide label SONG N LABEL|none", One::Label)?,
        "slide.notes" => valued(desk, words, "slide notes SONG N TEXT|none", One::Notes)?,
        "slide.hotkey" => valued(desk, words, "slide hotkey SONG N KEY|none", One::Hotkey)?,
        // As the slide's menu has it: on to the next slide by itself after so long (and, on the
        // Announcements layer, how long the slide is shown).
        "slide.go-next" => valued(desk, words, "slide go-next SONG N SECONDS|none", One::GoNext)?,
        "slide.enable" | "slide.disable" => one_slide(desk, words, One::Enable(id == "slide.enable"))?,
        "slide.checked" => one_slide(desk, words, One::Checked)?,
        "slide.transition" => match words {
            [song, number, kind @ ..] if !kind.is_empty() => {
                // One that can't be read is refused before the song is looked for.
                parse_transition(kind, None)?;
                (desk.found(song)?, Edit::Transition { number: number.clone(), kind: kind.to_vec() })
            }
            _ => return Err("slide transition SONG N KIND [SECONDS] | none".to_owned()),
        },
        // The song theme's template the slide is drawn with.
        "slide.template" => {
            let usage = "slide template SONG N TEMPLATE|auto";
            let [song, number, name @ ..] = words else { return Err(usage.to_owned()) };
            if name.is_empty() {
                return Err(usage.to_owned());
            }
            let at = desk.found(song)?;
            (at, Edit::Template { number: number.clone(), wanted: name.join(" ") })
        }
        // The picture or video from the media bin put behind the words when the slide goes on
        // screen.
        "slide.media" => {
            let usage = "slide media SONG N MEDIA-ITEM|none";
            let [song, number, name @ ..] = words else { return Err(usage.to_owned()) };
            if name.is_empty() {
                return Err(usage.to_owned());
            }
            let wanted = name.join(" ");
            let item = if wanted.eq_ignore_ascii_case("none") {
                None
            } else {
                let bin = desk.show().media();
                let at = find_media(bin, &wanted)?;
                Some((bin[at].id, bin[at].name.clone()))
            };
            one_slide(desk, &[song.clone(), number.clone()], One::Media(item))?
        }
        "slide.macro" | "slide.timer" => runs(desk, words, id == "slide.macro")?,
        // The address of the slide's web page box (one filling the slide, behind its words, is
        // made if it has none), or the box taken off.
        "slide.web" | "slide.web-off" => {
            let usage = "slide web SONG N URL|off   (an https:// address)";
            let [song, number, address] = words else { return Err(usage.to_owned()) };
            let off = address.eq_ignore_ascii_case("off") || address.eq_ignore_ascii_case("none");
            let address = if off { String::new() } else { slide_web_address(address) };
            let label = crate::slide_cli::costly_web_label(&address);
            if !off && let Some(refused) = slide_web_refused(&address) {
                return Err(refused);
            }
            one_slide(desk, &[song.clone(), number.clone()], One::Web { off, address, label })?
        }
        other => return Err(format!("{other} isn't a slide command.")),
    })
}

const STYLE_USAGE: &str =
    "slide style SONG N|all [OBJECT] key=value … [--chars FROM-TO]   (or reset; settings: slide style keys)";
const FRAME_USAGE: &str = "slide frame SONG N|all OBJECT x=… y=… w=… h=…   (or reset, back to the theme's place)";

/// One slide's song and number, the words after them the value (`--yes`, which an old script
/// may send, left out): `SONG N …`.
fn one_slide(desk: &impl Desk, words: &[String], how: One) -> Result<(usize, Edit), String> {
    let words: Vec<String> = words.iter().filter(|word| *word != "--yes").cloned().collect();
    let [song, number, rest @ ..] = words.as_slice() else {
        return Err("Which song and slide? (SONG N)".to_owned());
    };
    let at = desk.found(song)?;
    Ok((at, Edit::One { number: number.clone(), value: rest.join(" "), how }))
}

/// The same, for a change that takes a value: `usage` when there are fewer than three words.
fn valued(desk: &impl Desk, words: &[String], usage: &str, how: One) -> Result<(usize, Edit), String> {
    if words.len() < 3 {
        return Err(usage.to_owned());
    }
    one_slide(desk, words, how)
}

/// The transition a slide's new one takes its direction from, unless one is typed: its own, else
/// its song's, else the one under the slides, as the slide menu's picker starts.
fn transition_was(desk: &impl Desk, presentation: &Presentation, number: &str) -> Option<Transition> {
    let own = number
        .parse::<usize>()
        .ok()
        .and_then(|n| presentation.slide(n.checked_sub(1)?))
        .and_then(|(_, slide)| slide.transition);
    own.or(presentation.transition).or(desk.state().map(|state| state.transition))
}

/// `slide add SONG [after N] [group NAME] WORDS | --blank | --media ITEM`, read as its handler
/// read it.
fn added(desk: &impl Desk, words: &[String]) -> Result<(usize, Edit), String> {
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
    let made = match media {
        Some(typed) => {
            let bin = desk.show().media();
            let item = &bin[find_media(bin, &typed)?];
            Made::Media { slide: Box::new(crate::home::linked_media_slide(item)), name: item.name.clone() }
        }
        None if blank => Made::Blank,
        None => Made::Words(text),
    };
    Ok((desk.found(song)?, Edit::Add { after, group, made }))
}

/// `slide macro SONG N MACRO|none` and `slide timer SONG N TIMER|none`: a macro the slide runs,
/// or a timer it starts, when it goes on screen, as dropping the macro's or the timer's card on
/// the slide does; `none` takes them all off, and `MACRO off` (`TIMER off`) only that one.
fn runs(desk: &impl Desk, words: &[String], a_macro: bool) -> Result<(usize, Edit), String> {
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
    let state = desk.state().ok_or("The app isn't ready.")?;
    let one = if wanted.eq_ignore_ascii_case("none") {
        None
    } else if a_macro {
        let names: Vec<String> = state.macros.iter().map(|made| made.name.clone()).collect();
        let ids: Vec<Uuid> = state.macros.iter().map(|made| made.id).collect();
        let at = find_by_id("macro", &names, &ids, &wanted)?;
        Some((ids[at], names[at].clone()))
    } else {
        let names: Vec<String> = state.timers.iter().map(|timer| timer.name.clone()).collect();
        let ids: Vec<Uuid> = state.timers.iter().map(|timer| timer.id).collect();
        let at = find_by_id("timer", &names, &ids, &wanted)?;
        Some((ids[at], names[at].clone()))
    };
    one_slide(desk, &[song.clone(), number.clone()], One::Runs { a_macro, one, off })
}

/// A change worked out from the song as it is (`song`, at `at`), as its handler worked it out:
/// the song as it would be, the words for a person, and the reply. The handler's refusals for
/// what it found in the song.
fn build(desk: &impl Desk, at: usize, song: &Arc<Presentation>, edit: &Edit) -> Result<Built, String> {
    let title = song.title.as_str();
    let mut built = match edit {
        Edit::Text { number, object, words } => {
            let index = slide_number(number, song)?;
            let (_, slide) = song.slide(index).ok_or("No such slide.")?;
            let which = find_object(slide, object.as_deref())?;
            let mut changed = slide.clone();
            if !matches!(changed.objects[which].kind, ObjectKind::Text { .. }) {
                return Err(format!("Object {} has no words.", which + 1));
            }
            changed.objects[which].set_text(words);
            let name = object_name(&changed.objects[which]);
            let shown = words.replace('\n', " / ");
            let after = song.with_slide(index, changed).ok_or("No such slide.")?;
            let said = tf(
                "control.plan.slide.text",
                "Set the words of {object} on slide {slide} of {song}: \u{201c}{words}\u{201d}.",
                &[("object", &name), ("slide", &(index + 1).to_string()), ("song", title), ("words", &shown)],
            );
            let text = format!("{title}, slide {}: {name} now says \"{shown}\".", index + 1);
            let data = json!({"slides": [index + 1], "object": name, "words": words});
            edited(after, vec![index], said, data, text)
        }
        Edit::Style { which, rest, chars } => {
            let slides: Vec<usize> = if which.eq_ignore_ascii_case("all") {
                (0..song.slide_count()).collect()
            } else {
                vec![slide_number(which, song)?]
            };
            // An object named first, unless the first word is a setting or reset.
            let (object, settings) = match rest.as_slice() {
                [first, more @ ..] if !first.contains('=') && !first.eq_ignore_ascii_case("reset") => {
                    (Some(first.as_str()), more)
                }
                rest => (None, rest),
            };
            if settings.is_empty() {
                return Err(STYLE_USAGE.to_owned());
            }
            let mut changed_song = (**song).clone();
            let mut said = Vec::new();
            let mut touched = Vec::new();
            let mut name = String::new();
            for index in &slides {
                let (_, slide) = changed_song.slide(*index).ok_or("No such slide.")?;
                let mut changed = slide.clone();
                // With all the slides, one without that object is passed over.
                let which = if slides.len() > 1 {
                    find_object_if_there(&changed, object)?
                } else {
                    Some(find_object(&changed, object)?)
                };
                let Some(which) = which else { continue };
                touched.push(*index);
                let ObjectKind::Text { text, style, spans, paragraphs } = &mut changed.objects[which].kind else {
                    return Err(format!("Object {} has no words to style.", which + 1));
                };
                said = match chars {
                    Some((from, to)) => style_words(text.chars().count(), spans, *from, *to, settings)?,
                    None => {
                        let before = style.clone();
                        let said = apply_settings(style, settings)?;
                        sp_model::paragraphs::follow_box(paragraphs, &before, style);
                        said
                    }
                };
                name = object_name(&changed.objects[which]);
                changed_song = changed_song.with_slide(*index, changed).ok_or("No such slide.")?;
            }
            if said.is_empty() {
                return Err("No slide has that object.".to_owned());
            }
            let settings = said.join(", ");
            let (place, words) = if slides.len() > 1 {
                let words = tn(
                    "control.plan.slide.style_all",
                    touched.len() as u64,
                    "Change {object} on {n} slide of {song}: {settings}.",
                    "Change {object} on {n} slides of {song}: {settings}.",
                    &[("object", &name), ("song", title), ("settings", &settings)],
                );
                ("every slide".to_owned(), words)
            } else {
                let number = (slides[0] + 1).to_string();
                let words = tf(
                    "control.plan.slide.style",
                    "Change {object} on slide {slide} of {song}: {settings}.",
                    &[("object", &name), ("slide", &number), ("song", title), ("settings", &settings)],
                );
                (format!("slide {number}"), words)
            };
            let numbers: Vec<usize> = touched.iter().map(|index| index + 1).collect();
            let data = json!({"slides": numbers, "object": name, "settings": said});
            edited(changed_song, touched, words, data, format!("{title}, {place}: {settings}."))
        }
        Edit::Frame { number, object, settings } => {
            let every = number.eq_ignore_ascii_case("all");
            let slides: Vec<usize> =
                if every { (0..song.slide_count()).collect() } else { vec![slide_number(number, song)?] };
            let theme = desk.theme(at);
            let reset = settings.iter().any(|w| w.eq_ignore_ascii_case("reset"));
            let mut changed_song = (**song).clone();
            let mut last = None;
            let mut touched = Vec::new();
            for index in &slides {
                let (_, slide) = changed_song.slide(*index).ok_or("No such slide.")?;
                // With all the slides, one without that object is passed over.
                let which = if every {
                    find_object_if_there(slide, Some(object))?
                } else {
                    Some(find_object(slide, Some(object))?)
                };
                let Some(which) = which else { continue };
                touched.push(*index);
                let mut changed = slide.clone();
                let placed = theme.place_on(slide, slide.objects[which].role.as_ref());
                let target = &mut changed.objects[which];
                target.frame = if reset { None } else { Some(set_frame(target.frame.unwrap_or(placed), settings)?) };
                last = Some((object_name(target), target.frame.unwrap_or(placed), *index));
                changed_song = changed_song.with_slide(*index, changed).ok_or("No such slide.")?;
            }
            let Some((name, frame, index)) = last else { return Err("No slide has that object.".to_owned()) };
            // Said, though not refused: a box partly or wholly off the slide.
            let (slide_w, slide_h) = (sp_model::SLIDE_WIDTH, sp_model::SLIDE_HEIGHT);
            let outside =
                frame.x + frame.w <= 0.0 || frame.y + frame.h <= 0.0 || frame.x >= slide_w || frame.y >= slide_h;
            let partly = frame.x < 0.0 || frame.y < 0.0 || frame.x + frame.w > slide_w || frame.y + frame.h > slide_h;
            let warning = if outside {
                format!(" It is off the slide ({slide_w:.0} x {slide_h:.0}), so it won't show.")
            } else if partly {
                format!(" Part of it is off the slide ({slide_w:.0} x {slide_h:.0}).")
            } else {
                String::new()
            };
            let place = if every { "every slide".to_owned() } else { format!("slide {}", index + 1) };
            let at_words = format!("x={:.0} y={:.0} w={:.0} h={:.0}", frame.x, frame.y, frame.w, frame.h);
            let text = format!("{title}, {place}: {name} at {at_words}.{warning}");
            let words = if every {
                tn(
                    "control.plan.slide.frame_all",
                    touched.len() as u64,
                    "Put {object} on {n} slide of {song} at {frame}.",
                    "Put {object} on {n} slides of {song} at {frame}.",
                    &[("object", &name), ("song", title), ("frame", &at_words)],
                )
            } else {
                tf(
                    "control.plan.slide.frame",
                    "Put {object} on slide {slide} of {song} at {frame}.",
                    &[("object", &name), ("slide", &(index + 1).to_string()), ("song", title), ("frame", &at_words)],
                )
            };
            let numbers: Vec<usize> = touched.iter().map(|index| index + 1).collect();
            let data = json!({
                "slides": numbers, "object": name, "reset": reset,
                "frame": {"x": frame.x, "y": frame.y, "w": frame.w, "h": frame.h},
            });
            edited(changed_song, touched, words, data, text)
        }
        Edit::Link { number, object, link } => {
            let every = number.eq_ignore_ascii_case("all");
            let slides: Vec<usize> =
                if every { (0..song.slide_count()).collect() } else { vec![slide_number(number, song)?] };
            let mut changed_song = (**song).clone();
            let mut last = None;
            let mut touched = Vec::new();
            for index in slides {
                let (_, slide) = changed_song.slide(index).ok_or("No such slide.")?;
                // With all the slides, one without that object is passed over.
                let which = if every {
                    find_object_if_there(slide, Some(object))?
                } else {
                    Some(find_object(slide, Some(object))?)
                };
                let Some(which) = which else { continue };
                let mut changed = slide.clone();
                let target = &mut changed.objects[which];
                match link.put_on(target) {
                    Ok(()) => {}
                    Err(_) if every => continue,
                    Err(problem) => return Err(problem),
                }
                last = Some((object_name(target), link_words(target)));
                touched.push(index);
                changed_song = changed_song.with_slide(index, changed).ok_or("No such slide.")?;
            }
            let Some((name, links)) = last else { return Err("No slide has that object.".to_owned()) };
            let numbers: Vec<usize> = touched.iter().map(|index| index + 1).collect();
            let place = match numbers.as_slice() {
                [number] if !every => format!("slide {number}"),
                _ => "every slide".to_owned(),
            };
            let text = format!("{title}, {place}: {}", follows(&name, &links));
            let joined = links.join(", ");
            let slide = numbers.first().map(usize::to_string).unwrap_or_default();
            let named = [("object", name.as_str()), ("song", title), ("slide", slide.as_str()), ("links", &joined)];
            let n = numbers.len() as u64;
            let words = match (every, links.is_empty()) {
                (true, true) => tn(
                    "control.plan.link.slides_none",
                    n,
                    "{object} on {n} slide of {song} follows no live values.",
                    "{object} on {n} slides of {song} follows no live values.",
                    &named,
                ),
                (true, false) => tn(
                    "control.plan.link.slides",
                    n,
                    "{object} on {n} slide of {song} follows {links}.",
                    "{object} on {n} slides of {song} follows {links}.",
                    &named,
                ),
                (false, true) => tf(
                    "control.plan.link.slide_none",
                    "{object} on slide {slide} of {song} follows no live values.",
                    &named,
                ),
                (false, false) => {
                    tf("control.plan.link.slide", "{object} on slide {slide} of {song} follows {links}.", &named)
                }
            };
            edited(changed_song, touched, words, json!({"slides": numbers, "object": name, "links": links}), text)
        }
        Edit::Add { after, group, made } => {
            let count = song.slide_count();
            if let Some(after) = after
                && !(1..=count).contains(after)
            {
                return Err(no_such_slide(title, count, &after.to_string()));
            }
            // A new slide at the end, laid out like the one before it, with the words in it; then
            // moved after the slide named, and starting a group if one was named.
            let (mut changed, new) = song.with_slide_added();
            changed = match made {
                Made::Media { slide, .. } => changed.with_slide(new, (**slide).clone()),
                Made::Blank => Some(changed),
                Made::Words(text) => changed.with_slide_text(new, text, ""),
            }
            .ok_or("The slide could not be made.")?;
            let mut place = new;
            if let Some(after) = *after
                && after < count
            {
                let (moved, _) =
                    changed.with_slides_moved(&[new], after - 1, true).ok_or("The slide could not be moved.")?;
                changed = moved;
                place = after;
            }
            if let Some(group) = group {
                // Only the new slide goes into the group: a slide after it that was in the same
                // group stays in that group (which then goes on after the new one).
                let was = changed.slide(place).map(|(g, _)| g.name.clone()).unwrap_or_default();
                let next_was_same = changed.slide(place + 1).is_some_and(|(g, _)| g.name == was)
                    && changed.slide(place).is_some_and(|(g, _)| {
                        g.slides.first().map(|s| s.id) != changed.slide(place + 1).map(|(_, s)| s.id)
                    });
                changed = changed.with_group_starting(place, group).ok_or("The group could not be made.")?;
                if next_was_same && !was.is_empty() {
                    changed = changed.with_group_starting(place + 1, &was).ok_or("The group could not be made.")?;
                }
            }
            let number = (place + 1).to_string();
            let mut words = match made {
                Made::Words(_) => tf(
                    "control.plan.slide.add",
                    "Add slide {slide} to {song}, with the words given.",
                    &[("slide", &number), ("song", title)],
                ),
                Made::Blank => tf(
                    "control.plan.slide.add_blank",
                    "Add slide {slide} to {song}, empty and laid out like the one before it.",
                    &[("slide", &number), ("song", title)],
                ),
                Made::Media { name, .. } => tf(
                    "control.plan.slide.add_media",
                    "Add slide {slide} to {song}, which shows {media}.",
                    &[("slide", &number), ("song", title), ("media", name)],
                ),
            };
            if let Some(group) = group {
                words.push(' ');
                words.push_str(&tf("control.plan.slide.in_group", "It starts the group {group}.", &[("group", group)]));
            }
            let (shows, media) = match made {
                Made::Media { name, .. } => (format!(", which shows {name}"), json!(name)),
                _ => (String::new(), Value::Null),
            };
            let data = json!({"slides": [place + 1], "group": group, "media": media});
            put(changed, words, data, format!("{title}: added slide {number}{shows}."))
        }
        Edit::Several { picks, how } => {
            let (names, ids): (Vec<String>, Vec<Uuid>) =
                song.slides().map(|(group, slide)| (group.name.clone(), slide.id)).unzip();
            let places = super::ids::resolve("slide", &names, &ids, picks)
                .map_err(|problem| format!("{problem} {title} has {} slides; nothing was changed.", ids.len()))?;
            let (changed, said, things) = match how {
                Many::Delete => slides_deleted(song, &places)?,
                Many::Duplicate => slides_copied(song, &places)?,
                Many::Move(target) => slides_moved(song, &places, *target)?,
            };
            let numbers: Vec<usize> = places.iter().map(|place| place + 1).collect();
            let listed = numbers.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
            let n = places.len() as u64;
            let last = (places.last().copied().unwrap_or_default() + 1).to_string();
            let words = match (how, &changed) {
                (Many::Move(target), None) => tn(
                    "control.plan.slide.there_already",
                    n,
                    "{n} slide of {song} ({slides}) is at place {to} already: nothing changes.",
                    "{n} slides of {song} ({slides}) are at place {to} already: nothing changes.",
                    &[("slides", &listed), ("song", title), ("to", &target.to_string())],
                ),
                (Many::Move(target), Some(_)) => tn(
                    "control.plan.slide.move_several",
                    n,
                    "Move {n} slide of {song} ({slides}) to place {to}.",
                    "Move {n} slides of {song} ({slides}) together to place {to}.",
                    &[("slides", &listed), ("song", title), ("to", &target.to_string())],
                ),
                (Many::Delete, _) => tn(
                    "control.plan.slide.delete",
                    n,
                    "Delete {n} slide of {song}: {slides}.",
                    "Delete {n} slides of {song}: {slides}.",
                    &[("slides", &listed), ("song", title)],
                ),
                (Many::Duplicate, _) => tn(
                    "control.plan.slide.duplicate",
                    n,
                    "Copy {n} slide of {song} ({slides}); the copy goes after slide {last}.",
                    "Copy {n} slides of {song} ({slides}); the copies go after slide {last}.",
                    &[("slides", &listed), ("song", title), ("last", &last)],
                ),
            };
            let things = things
                .into_iter()
                .map(|mut thing| {
                    thing["song"] = json!(song.title);
                    thing["song_id"] = json!(song.id);
                    thing
                })
                .collect();
            let data = json!({"slides": numbers});
            let text = format!("{title}: {said}.");
            match changed {
                Some(changed) => Built { things, ..put(changed, words, data, text) },
                // Nothing to change: nothing is put.
                None => Built { after: None, ..put((**song).clone(), words, data, text) },
            }
        }
        Edit::One { number, value, how } => one_built(song, number, value, how)?,
        Edit::Template { number, wanted } => {
            let theme = desk.theme(at);
            let template = if wanted.eq_ignore_ascii_case("auto") {
                None
            } else {
                let names: Vec<String> = theme.templates.iter().map(|t| t.name.clone()).collect();
                let ids: Vec<Uuid> = theme.templates.iter().map(|t| t.id).collect();
                let at = find_by_id("template", &names, &ids, wanted).map_err(|problem| {
                    format!("{problem} The theme {} has: {}, or auto.", theme.name, names.join(", "))
                })?;
                Some((ids[at], names[at].clone()))
            };
            one_built(song, number, "", &One::Template(template))?
        }
        Edit::Transition { number, kind } => {
            let transition = parse_transition(kind, transition_was(desk, song, number))?;
            one_built(song, number, "", &One::Transition(transition))?
        }
    };
    built.screens = screens(desk, at, &built);
    if let Some(screens) = built.screens {
        built.words.push(' ');
        built.words.push_str(&screens.said());
    }
    Ok(built)
}

/// One slide's change ([`one`]), the slide found by its number or id in the song as it is.
fn one_built(song: &Presentation, number: &str, value: &str, how: &One) -> Result<Built, String> {
    let (title, count) = (song.title.as_str(), song.slide_count());
    // (A song read again may have fewer slides than when the place was first looked at.)
    if let One::Move(target) = how
        && !(1..=count).contains(target)
    {
        return Err(format!("{title} has {count} slides; there is no place {target}."));
    }
    let index = match slide_by_id(song, number)? {
        Some(index) => index,
        None => {
            number
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=count).contains(n))
                .ok_or_else(|| no_such_slide(title, count, number))?
                - 1
        }
    };
    let (changed, said, words, data) = one(song, index, value, how)?;
    Ok(put(changed, words, data, format!("{title}: {said}.")))
}

/// A song changed as the window changes its slides, shown at once.
fn put(after: Presentation, words: String, data: Value, text: String) -> Built {
    Built {
        after: Some(Arc::new(after)),
        edited: false,
        touched: Vec::new(),
        things: Vec::new(),
        screens: None,
        words,
        data,
        text,
    }
}

/// A song whose slides at `touched` had their objects changed, as the Edit view changes them.
fn edited(after: Presentation, touched: Vec<usize>, words: String, data: Value, text: String) -> Built {
    Built { edited: true, touched, ..put(after, words, data, text) }
}

/// What the screens do once `built` is put, while a slide of the song at `at` is on screen: a
/// change to the objects of the slide on screen shows at once with Live Edit on, and else when
/// it is next shown; any other change to the song shows at once, the slide on screen staying
/// there wherever in the song it now is, but it comes off when the song hasn't it any more
/// (`put_song::Kind::Slides`), and one kept on screen as it was, since a change made with Live Edit
/// off, stays so until next shown.
fn screens(desk: &impl Desk, at: usize, built: &Built) -> Option<Screens> {
    let after = built.after.as_ref()?;
    let live = desk.show().live().filter(|live| live.presentation == at)?;
    if built.edited {
        let live_edit = desk.state().is_some_and(|state| state.live_edit);
        return built.touched.contains(&live.slide).then_some(if live_edit {
            Screens::Now
        } else {
            Screens::WhenShown
        });
    }
    screens_of_a_song(desk.show(), at, after)
}

/// What the screens do once the whole song at `at` is put as `after` (`put_song::Kind::Slides`), while
/// a slide of it is on screen: see [`screens`].
pub(crate) fn screens_of_a_song(show: &Show, at: usize, after: &Presentation) -> Option<Screens> {
    let live = show.live().filter(|live| live.presentation == at)?;
    let held = match (show.live_presentation(), show.presentations().get(at)) {
        (Some((shown, _)), Some(now)) => !Arc::ptr_eq(shown, now),
        _ => false,
    };
    let now = show.presentations().get(at)?;
    Some(if !stays(now, after, live.slide) {
        Screens::TakenOff
    } else if held {
        Screens::WhenShown
    } else {
        Screens::Now
    })
}

/// Whether the slide at `up` in `now` stays on screen once the song is `after`, as
/// `Show::put_presentation` puts it: found by its id, or by its place in a song made anew.
fn stays(now: &Presentation, after: &Presentation, up: usize) -> bool {
    if now.shares_slides(after) {
        now.slide(up).is_some_and(|(_, up)| after.slides().any(|(_, slide)| slide.id == up.id))
    } else {
        up < after.slide_count()
    }
}

/// What the screens do once the song at `at` has the words of `after`, as Edit Words puts them
/// (`put_song::Kind::Words`), while a slide of it is on screen.
pub(crate) fn screens_of_new_words(show: &Show, at: usize, after: &Presentation, live_edit: bool) -> Option<Screens> {
    let live = show.live().filter(|live| live.presentation == at)?;
    let now = show.presentations().get(at)?;
    Some(match (stays(now, after, live.slide), live_edit) {
        (false, _) => Screens::TakenOff,
        (true, true) => Screens::Now,
        (true, false) => Screens::WhenShown,
    })
}

/// One slide's change: the song as it would be, what the reply says of it, the words for a
/// person, and the details for a program.
type OneChanged = (Presentation, String, String, Value);

/// One slide's change, worked out as its handler worked it out (`slide_edit`): what [`OneChanged`]
/// holds, or the handler's refusal.
fn one(song: &Presentation, index: usize, value: &str, how: &One) -> Result<OneChanged, String> {
    let cannot = || "That can't be done to that slide.".to_owned();
    let title = song.title.as_str();
    let number = (index + 1).to_string();
    let n = number.as_str();
    let (_, slide) = song.slide(index).ok_or_else(cannot)?;
    let slide_data = json!({"number": index + 1, "id": slide.id.to_string()});
    let whole = |after: Presentation, said: String, words: String, mut data: Value| -> Result<OneChanged, String> {
        data["slides"] = json!([index + 1]);
        data["slide"] = slide_data.clone();
        Ok((after, said, words, data))
    };
    // Changes to the song's slides, then changes to the slide itself, put in its place.
    match how {
        One::Delete => {
            let after = song.without_slide(index).ok_or_else(cannot)?;
            let words = tf(
                "control.plan.slide.delete_one",
                "Delete slide {slide} of {song}.",
                &[("slide", n), ("song", title)],
            );
            return whole(after, format!("deleted slide {n}"), words, json!({}));
        }
        One::Duplicate => {
            let after = song.with_slides_after(index, std::slice::from_ref(slide)).ok_or_else(cannot)?;
            let words = tf(
                "control.plan.slide.duplicate_one",
                "Copy slide {slide} of {song}; the copy goes after it.",
                &[("slide", n), ("song", title)],
            );
            return whole(after, format!("copied slide {n} after it"), words, json!({}));
        }
        One::Move(target) => {
            let to = target - 1;
            let place = target.to_string();
            if to == index {
                let words = tf(
                    "control.plan.slide.at_place",
                    "Slide {slide} of {song} is at place {to} already; it stays there.",
                    &[("slide", n), ("song", title), ("to", &place)],
                );
                return whole(song.clone(), format!("slide {n} is there already"), words, json!({"to": target}));
            }
            let (moved, _) = song.with_slides_moved(&[index], to, to > index).ok_or_else(cannot)?;
            // It takes the group of the place it lands in.
            let group = moved.slide(to).map(|(group, _)| group.name.clone()).unwrap_or_default();
            let joined = if group.is_empty() { String::new() } else { format!("; it is now in {group}") };
            let words = tf(
                "control.plan.slide.move",
                "Move slide {slide} of {song} to place {to}.",
                &[("slide", n), ("song", title), ("to", &place)],
            );
            return whole(moved, format!("moved slide {n} to {target}{joined}"), words, json!({"to": target}));
        }
        One::Group => {
            let after = song.with_group_starting(index, value).ok_or_else(cannot)?;
            let words = tf(
                "control.plan.slide.group",
                "Slide {slide} of {song} starts the group {group}.",
                &[("slide", n), ("song", title), ("group", value)],
            );
            return whole(after, format!("slide {n} starts the group {value}"), words, json!({"group": value}));
        }
        _ => {}
    }
    let mut changed = slide.clone();
    let (said, words, data) = match how {
        One::Delete | One::Duplicate | One::Move(_) | One::Group => return Err(cannot()),
        One::Label => {
            changed.label = (!value.eq_ignore_ascii_case("none")).then(|| value.to_owned());
            let words = match &changed.label {
                Some(label) => tf(
                    "control.plan.slide.label",
                    "Label slide {slide} of {song} {label}.",
                    &[("slide", n), ("song", title), ("label", label)],
                ),
                None => tf(
                    "control.plan.slide.label_none",
                    "Take the label off slide {slide} of {song}.",
                    &[("slide", n), ("song", title)],
                ),
            };
            let said = format!("slide {n}: label {}", changed.label.as_deref().unwrap_or("none"));
            (said, words, json!({"label": changed.label}))
        }
        One::Notes => {
            changed.notes = (!value.eq_ignore_ascii_case("none")).then(|| value.replace("\\n", "\n"));
            let (said, words) = match changed.notes {
                Some(_) => (
                    "notes set",
                    tf(
                        "control.plan.slide.notes",
                        "Set the notes of slide {slide} of {song}.",
                        &[("slide", n), ("song", title)],
                    ),
                ),
                None => (
                    "no notes",
                    tf(
                        "control.plan.slide.notes_none",
                        "Take the notes off slide {slide} of {song}.",
                        &[("slide", n), ("song", title)],
                    ),
                ),
            };
            (format!("slide {n}: {said}"), words, json!({"notes": changed.notes}))
        }
        One::Enable(on) => {
            changed.enabled = *on;
            let (said, words) = if *on {
                (
                    "on (shown)",
                    tf(
                        "control.plan.slide.enable",
                        "Switch slide {slide} of {song} on: it is shown.",
                        &[("slide", n), ("song", title)],
                    ),
                )
            } else {
                (
                    "off (passed over)",
                    tf(
                        "control.plan.slide.disable",
                        "Switch slide {slide} of {song} off: it is passed over.",
                        &[("slide", n), ("song", title)],
                    ),
                )
            };
            (format!("slide {n} {said}"), words, json!({"enabled": on}))
        }
        One::Checked => {
            let (said, words) = match slide.check {
                Some(_) => (
                    format!("slide {n} marked as checked"),
                    tf(
                        "control.plan.slide.checked",
                        "Mark slide {slide} of {song} as checked.",
                        &[("slide", n), ("song", title)],
                    ),
                ),
                None => (
                    format!("slide {n} had nothing to check"),
                    tf(
                        "control.plan.slide.nothing_to_check",
                        "Slide {slide} of {song} has nothing to check.",
                        &[("slide", n), ("song", title)],
                    ),
                ),
            };
            changed.check = None;
            (said, words, json!({"check": Value::Null}))
        }
        One::Hotkey => {
            changed.hot_key = match value {
                none if none.eq_ignore_ascii_case("none") => None,
                key if key.chars().count() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) => {
                    key.chars().next().map(|c| c.to_ascii_uppercase())
                }
                other => return Err(format!("A hot key is one letter or digit, not {other}.")),
            };
            let shown = changed.hot_key.map_or("none".to_owned(), |c| c.to_string());
            let words = match changed.hot_key {
                Some(_) => tf(
                    "control.plan.slide.hotkey",
                    "Give slide {slide} of {song} the hot key {key}.",
                    &[("slide", n), ("song", title), ("key", &shown)],
                ),
                None => tf(
                    "control.plan.slide.hotkey_none",
                    "Take the hot key off slide {slide} of {song}.",
                    &[("slide", n), ("song", title)],
                ),
            };
            (format!("slide {n}: hot key {shown}"), words, json!({"hot_key": changed.hot_key}))
        }
        One::GoNext => {
            changed.advance = match value.parse::<f32>() {
                _ if value.eq_ignore_ascii_case("none") => None,
                Ok(seconds) if (1.0..=3600.0).contains(&seconds) => Some(seconds),
                _ => {
                    return Err(format!("Go to Next takes a number of seconds from 1 to 3600, or none, not {value}."));
                }
            };
            let (said, words) = match changed.advance {
                Some(seconds) => (
                    format!("goes to the next after {seconds} seconds"),
                    tf(
                        "control.plan.slide.go_next",
                        "Slide {slide} of {song} goes on to the next by itself after {seconds} seconds.",
                        &[("slide", n), ("song", title), ("seconds", &seconds.to_string())],
                    ),
                ),
                None => (
                    "doesn't go to the next by itself".to_owned(),
                    tf(
                        "control.plan.slide.go_next_none",
                        "Slide {slide} of {song} doesn't go on to the next by itself.",
                        &[("slide", n), ("song", title)],
                    ),
                ),
            };
            (format!("slide {n}: {said}"), words, json!({"advance": changed.advance}))
        }
        One::Transition(transition) => {
            changed.transition = *transition;
            let shown = transition_words(transition.as_ref());
            let words = tf(
                "control.plan.slide.transition",
                "Set the transition of slide {slide} of {song}: {transition}.",
                &[("slide", n), ("song", title), ("transition", &shown)],
            );
            (format!("slide {n}'s transition: {shown}"), words, json!({"transition": transition}))
        }
        One::Template(template) => {
            changed.template = template.as_ref().map(|(id, _)| *id);
            let (said, words) = match template {
                Some((_, name)) => (
                    format!("the template {name}"),
                    tf(
                        "control.plan.slide.template",
                        "Draw slide {slide} of {song} with the template {template}.",
                        &[("slide", n), ("song", title), ("template", name)],
                    ),
                ),
                None => (
                    "the template that suits it".to_owned(),
                    tf(
                        "control.plan.slide.template_auto",
                        "Draw slide {slide} of {song} with the template that suits it.",
                        &[("slide", n), ("song", title)],
                    ),
                ),
            };
            let named = template.as_ref().map(|(id, name)| json!({"id": id.to_string(), "name": name}));
            (format!("slide {n} uses {said}"), words, json!({"template": named}))
        }
        One::Media(item) => {
            changed.actions.retain(|action| !matches!(action, ShowAction::Media { .. }));
            if let Some((id, _)) = item {
                changed.actions.push(ShowAction::Media { id: *id });
            }
            let (said, words) = match item {
                Some((_, name)) => (
                    format!("shows {name} behind it"),
                    tf(
                        "control.plan.slide.media",
                        "Show {media} behind slide {slide} of {song}.",
                        &[("slide", n), ("song", title), ("media", name)],
                    ),
                ),
                None => (
                    "no media".to_owned(),
                    tf(
                        "control.plan.slide.media_none",
                        "Show no media behind slide {slide} of {song}.",
                        &[("slide", n), ("song", title)],
                    ),
                ),
            };
            let named = item.as_ref().map(|(id, name)| json!({"id": id.to_string(), "name": name}));
            (format!("slide {n} {said}"), words, json!({"media": named}))
        }
        One::Runs { a_macro, one, off } => {
            let start = |action: &ShowAction| matches!(action, ShowAction::Timer { act: sp_model::TimerDo::Start, .. });
            let (said, words) = match (one, *a_macro, *off) {
                (None, true, _) => {
                    changed.macros.clear();
                    (
                        "runs no macro".to_owned(),
                        tf(
                            "control.plan.slide.macro_none",
                            "Slide {slide} of {song} runs no macro.",
                            &[("slide", n), ("song", title)],
                        ),
                    )
                }
                (None, false, _) => {
                    changed.actions.retain(|action| !start(action));
                    (
                        "starts no timer".to_owned(),
                        tf(
                            "control.plan.slide.timer_none",
                            "Slide {slide} of {song} starts no timer.",
                            &[("slide", n), ("song", title)],
                        ),
                    )
                }
                (Some((id, name)), true, true) => {
                    changed.macros.retain(|have| have != id);
                    (
                        format!("no longer runs the macro {name}"),
                        tf(
                            "control.plan.slide.macro_off",
                            "Slide {slide} of {song} no longer runs the macro {macro}.",
                            &[("slide", n), ("song", title), ("macro", name)],
                        ),
                    )
                }
                (Some((id, name)), false, true) => {
                    changed.set_starts_timer(*id, false);
                    (
                        format!("no longer starts the timer {name}"),
                        tf(
                            "control.plan.slide.timer_off",
                            "Slide {slide} of {song} no longer starts the timer {timer}.",
                            &[("slide", n), ("song", title), ("timer", name)],
                        ),
                    )
                }
                (Some((id, name)), true, false) => {
                    let said = match changed.add_macro(*id) {
                        true => format!("runs the macro {name} when it goes on screen"),
                        false => format!("runs the macro {name} already"),
                    };
                    let words = tf(
                        "control.plan.slide.macro",
                        "Slide {slide} of {song} runs the macro {macro} when it goes on screen.",
                        &[("slide", n), ("song", title), ("macro", name)],
                    );
                    (said, words)
                }
                (Some((id, name)), false, false) => {
                    let said = match changed.set_starts_timer(*id, true) {
                        true => format!("starts the timer {name} when it goes on screen"),
                        false => format!("starts the timer {name} already"),
                    };
                    let words = tf(
                        "control.plan.slide.timer",
                        "Slide {slide} of {song} starts the timer {timer} when it goes on screen.",
                        &[("slide", n), ("song", title), ("timer", name)],
                    );
                    (said, words)
                }
            };
            let named = one.as_ref().map(|(id, name)| json!({"id": id.to_string(), "name": name}));
            let data = if *a_macro { json!({"macro": named, "off": off}) } else { json!({"timer": named, "off": off}) };
            (format!("slide {n} {said}"), words, data)
        }
        One::Web { off, address, label } => {
            // A paid page's address is named by its label only.
            let shown = label.clone().unwrap_or_else(|| address.clone());
            let (said, words) = if *off {
                changed.objects.retain(|object| !matches!(object.kind, ObjectKind::Web { .. }));
                (
                    format!("slide {n} has no web page"),
                    tf(
                        "control.plan.slide.web_off",
                        "Take the web page off slide {slide} of {song}.",
                        &[("slide", n), ("song", title)],
                    ),
                )
            } else {
                show_web_page(&mut changed, address);
                let said = match label {
                    Some(label) => format!("slide {n} shows {label}"),
                    None => format!("slide {n} shows the web page {address}"),
                };
                let words = tf(
                    "control.plan.slide.web",
                    "Slide {slide} of {song} shows the web page {page}.",
                    &[("slide", n), ("song", title), ("page", &shown)],
                );
                (said, words)
            };
            (said, words, json!({"web": (!off).then_some(shown)}))
        }
    };
    let after = song.with_slide(index, changed).ok_or_else(cannot)?;
    whole(after, said, words, data)
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    // Each row's first word is its id's: slide or view.
    let command = plan.id.split('.').next().unwrap_or("slide");
    let Step::Slides(planned) = plan.step else {
        return Err(Refusal::of(format!("{} isn't a slide command.", plan.id), command));
    };
    apply_on(app, planned, command)
}

/// A plan carried out with the songs as `desk` has them now: refused, with nothing changed, when
/// the song has changed since it was found; else carried out. The song is read again first if its
/// file changed outside the app, as finding it by its name always did, and the change is worked
/// out again from what was read.
pub(crate) fn apply_on(desk: &mut impl Desk, planned: Planned, command: &str) -> Outcome {
    let refused = |text: String| Refusal::of(text, command);
    if let Some(moved) = moved(desk, &planned) {
        return Err(moved);
    }
    let Planned { change, at, song: found } = planned;
    let fresh = match &change {
        Change::Slides { .. } => true,
        Change::Words { named, .. } => *named,
    };
    if fresh {
        desk.read_again(at);
    }
    let now = desk.show().presentations().get(at).cloned().ok_or_else(|| refused("That song is gone.".to_owned()))?;
    let (edit, built) = match change {
        Change::Words { .. } => {
            let text = sp_model::to_song_text(&now);
            desk.open_words(at, text);
            return Ok(Reply::done(format!("Editing the words of {}.", now.title)));
        }
        Change::Slides { edit, built } => (edit, built),
    };
    // Read again from its file: the change is worked out from what was read.
    let built = if same_song(&now, &found) { *built } else { build(desk, at, &now, &edit).map_err(refused)? };
    let mut reply = Reply::done(built.text);
    for thing in built.things {
        reply.changed(thing);
    }
    let Some(after) = built.after else { return Ok(reply) };
    let after = Arc::unwrap_or_clone(after);
    if built.edited {
        let on_screen =
            desk.show().live().is_some_and(|live| live.presentation == at && built.touched.contains(&live.slide));
        let shown = desk.put_edited(at, after).map_err(refused)?;
        if on_screen && !shown {
            reply.text.push(' ');
            reply.text.push_str(crate::object_cli::HELD_OFF_SCREENS);
        }
    } else {
        desk.put(at, after).map_err(refused)?;
    }
    Ok(reply)
}

/// Whether two versions of a song are the same: the same one, or alike in all.
fn same_song(now: &Arc<Presentation>, was: &Arc<Presentation>) -> bool {
    Arc::ptr_eq(now, was) || **now == **was
}

/// The refusal of a plan whose song has changed since it was made, or gone: `changed`, with
/// `data.moved` naming the part to look at again.
fn moved(desk: &impl Desk, planned: &Planned) -> Option<Refusal> {
    let now = desk.show().presentations().get(planned.at);
    // (Edit Words with no song named opens on the song the window shows, a deleted one too when
    // it was the only one.)
    let shown = matches!(planned.change, Change::Words { named: false, .. });
    let removed = !shown && desk.state().is_some_and(|state| state.removed_songs.contains(&planned.at));
    if !removed && now.is_some_and(|now| same_song(now, &planned.song)) {
        return None;
    }
    let text = tf(
        "control.plan.moved",
        "{what} changed since this was planned, so nothing was done. Look again, then try once more.",
        &[("what", &planned.song.title)],
    );
    let mut reply = Reply::refused(Code::Changed, text);
    reply.put("moved", json!(["song"]));
    Some(Refusal(reply))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::resolve::resolve;
    use crate::control::find;
    use sp_engine::Command;

    /// The app's songs, media bin, macros, timers and theme, without its windows. `outside`: what
    /// a song's file says once it changed outside the app, read in its place when the song is
    /// read again. `put` and `edited`: the songs put each way.
    struct Bench {
        show: Show,
        state: HomeState,
        theme: Arc<Theme>,
        outside: Vec<(usize, Arc<Presentation>)>,
        /// The theme the song read again from its file is drawn with, if another.
        outside_theme: Option<Arc<Theme>>,
        read_again: Vec<usize>,
        put: Vec<usize>,
        edited: Vec<usize>,
    }

    impl Desk for Bench {
        fn state(&self) -> Option<&HomeState> {
            Some(&self.state)
        }

        fn show(&self) -> &Show {
            &self.show
        }

        fn found(&self, typed: &str) -> Result<usize, String> {
            let titles: Vec<String> = self.show.presentations().iter().map(|song| song.title.clone()).collect();
            find("song", &titles, typed)
        }

        fn theme(&self, _at: usize) -> Arc<Theme> {
            self.theme.clone()
        }

        fn read_again(&mut self, at: usize) -> bool {
            self.read_again.push(at);
            let Some(place) = self.outside.iter().position(|(song, _)| *song == at) else { return false };
            let (_, read) = self.outside.remove(place);
            self.show.replace_presentation(at, read);
            if let Some(theme) = self.outside_theme.take() {
                self.theme = theme;
            }
            true
        }

        fn put(&mut self, at: usize, song: Presentation) -> Result<(), String> {
            let change = SongChange::new(at, song, Kind::Slides);
            crate::put_song::put_by_a_command(&mut self.show, &mut self.state, &change)?;
            self.put.push(at);
            Ok(())
        }

        fn put_edited(&mut self, at: usize, song: Presentation) -> Result<bool, String> {
            let change = SongChange::new(at, song, Kind::Objects);
            let shown = crate::put_song::put_by_a_command(&mut self.show, &mut self.state, &change)?;
            self.edited.push(at);
            Ok(shown)
        }

        fn open_words(&mut self, at: usize, text: String) {
            opened_words(&mut self.state, at, text, None);
        }
    }

    const AMAZING: usize = 0;
    const RIVER: usize = 1;

    /// Amazing Grace (one slide) and River (Verse 1, Chorus and Verse 2, a slide each); the
    /// picture Sunrise.jpg in the media bin; the macro Start and the timer Countdown; the
    /// built-in theme. Nothing on screen.
    fn a_bench() -> Bench {
        let mut bench = Bench {
            show: Show::new(Vec::new()),
            state: HomeState::default(),
            theme: Arc::new(Theme::builtin()),
            outside: Vec::new(),
            outside_theme: None,
            read_again: Vec::new(),
            put: Vec::new(),
            edited: Vec::new(),
        };
        for (title, words) in [
            ("Amazing Grace", "[Verse 1]\nAmazing grace"),
            ("River", "[Verse 1]\nOne\n\n[Chorus]\nTwo\n\n[Verse 2]\nThree"),
        ] {
            bench.show.add_presentation(Arc::new(sp_model::parse_song_text(title, words)));
        }
        bench.show.add_media(sp_model::MediaItem::new("Sunrise.jpg".to_owned(), "/nowhere/Sunrise.jpg".into()));
        bench.state.macros = vec![crate::macros::Macro::new("Start".to_owned())];
        bench.state.timers = vec![crate::timers::Timer::new("Countdown".to_owned())];
        bench.state.live_edit = false;
        bench
    }

    fn parsed(words: &[&str]) -> Parsed {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        resolve(&words).unwrap_or_else(|| panic!("{words:?} is a row"))
    }

    /// Everything a slide change could touch: the songs, what is on screen, Edit Words, and what
    /// the bench was asked to do.
    fn seen(bench: &Bench) -> Value {
        let songs: Vec<String> = bench.show.presentations().iter().map(|song| crate::control::song_rev(song)).collect();
        let left: Vec<(usize, String)> =
            bench.state.words_left.iter().map(|left| (left.song, left.typed.clone())).collect();
        json!({
            "songs": songs,
            "live": format!("{:?}", bench.show.live()),
            "reflow": bench.state.reflow,
            "left": left,
            "read_again": bench.read_again,
            "put": bench.put,
            "edited": bench.edited,
        })
    }

    fn river(bench: &Bench) -> &Presentation {
        &bench.show.presentations()[RIVER]
    }

    fn slide(bench: &Bench, number: usize) -> &Slide {
        river(bench).slide(number - 1).map(|(_, slide)| slide).unwrap_or_else(|| panic!("no slide {number}"))
    }

    /// The slide open in the editor is never taken away by a command: refused before anything is
    /// changed, in the plan, and when it was opened there after the plan was made.
    #[test]
    fn the_slide_open_in_the_editor_is_not_deleted_by_a_command() {
        let why = "Slide 2 of River is open in the editor at the computer, so nothing was changed. Close it there, then try again.";
        let open = |bench: &mut Bench| {
            let at = sp_engine::SlideRef { presentation: RIVER, slide: 1 };
            bench.state.editing = crate::editor::EditDraft::of(&bench.show, at);
        };
        for words in [&["slide", "delete", "River", "2"][..], &["slide", "delete", "River", "1,2"]] {
            let mut bench = a_bench();
            let early = plan_on(&bench, &parsed(words)).expect("nothing is open yet");
            open(&mut bench);
            let before = seen(&bench);
            assert_eq!(plan_on(&bench, &parsed(words)).err().as_deref(), Some(why), "{words:?}");
            let Refusal(refused) = apply_on(&mut bench, early, "slide").expect_err("refused");
            assert_eq!((refused.text.as_str(), refused.code.as_deref()), (why, Some("editing_at_computer")));
            let mut after = seen(&bench);
            after["read_again"] = before["read_again"].clone();
            assert_eq!(after, before, "{words:?}: nothing changed");
        }
        // Any other slide goes, and the open one's own settings change.
        for words in [&["slide", "delete", "River", "1"][..], &["slide", "label", "River", "2", "End"]] {
            let mut bench = a_bench();
            open(&mut bench);
            let planned = plan_on(&bench, &parsed(words)).unwrap_or_else(|why| panic!("{words:?}: {why}"));
            assert!(apply_on(&mut bench, planned, "slide").is_ok(), "{words:?}");
        }
    }

    /// Whether `said` is `expected`, where each … in `expected` stands for any words.
    fn fits(said: &str, expected: &str) -> bool {
        let parts: Vec<&str> = expected.split('…').collect();
        let (first, last) = (parts[0], parts[parts.len() - 1]);
        if parts.len() == 1 {
            return said == expected;
        }
        if !said.starts_with(first) || !said.ends_with(last) || said.len() < first.len() + last.len() {
            return false;
        }
        let mut rest = &said[first.len()..said.len() - last.len()];
        for part in &parts[1..parts.len() - 1] {
            match rest.find(part) {
                Some(at) => rest = &rest[at + part.len()..],
                None => return false,
            }
        }
        true
    }

    /// What `control()` names after a command: what its reply named itself, then each song
    /// replaced (`revs::name_changes`), those named already left out.
    fn named(reply: &Reply, before: &[Arc<Presentation>], bench: &Bench) -> Vec<Value> {
        let mut named: Vec<Value> = reply.data.get("changed").and_then(Value::as_array).cloned().unwrap_or_default();
        let songs = crate::control::revs::songs_compared(
            before,
            &[],
            bench.show.presentations(),
            &[],
            |_| true,
            |song| crate::control::song_rev(song),
        );
        for song in songs {
            if !named.iter().any(|have| have["kind"] == song["kind"] && have["id"] == song["id"]) {
                named.push(song);
            }
        }
        named
    }

    /// The plan's `changed` is the real call's, but for what only the real call knows: a made
    /// slide's id, and the revision of a song given a slide or group with an id of its own.
    fn same_but_made(predicted: &[Value], real: &[Value], words: &[&str]) {
        assert_eq!(predicted.len(), real.len(), "{words:?}: {predicted:?} / {real:?}");
        for (plan, real) in predicted.iter().zip(real) {
            let (Some(plan), Some(real)) = (plan.as_object(), real.as_object()) else { panic!("{words:?}") };
            for (key, value) in real {
                match plan.get(key) {
                    Some(said) => assert_eq!(said, value, "{words:?}: {key}"),
                    None => assert!(
                        (key == "id" && real.get("made") == Some(&json!(true)))
                            || (key == "rev" && real.get("kind") == Some(&json!("song"))),
                        "{words:?}: the plan leaves out {key}"
                    ),
                }
            }
            assert!(plan.keys().all(|key| real.contains_key(key)), "{words:?}: {plan:?} / {real:?}");
        }
    }

    /// Each slide row's plan changes nothing and says what would change, and carrying it out does
    /// that, answering as the command always did. What the plan says would change (`changed`) is
    /// what `control()` then names, but for what only the real call knows.
    #[test]
    fn a_slide_plan_changes_nothing_and_carrying_it_out_does_what_it_said() {
        let template = Theme::builtin().templates.last().map(|made| made.name.clone()).expect("a template");
        let drawn = (
            format!("Draw slide 2 of River with the template {template}."),
            format!("River: slide 2 uses the template {template}."),
        );
        #[allow(clippy::type_complexity)]
        let rows: &[(&[&str], &str, &str, fn(&Bench) -> bool)] = &[
            (
                &["slide", "text", "River", "2", "New\\nwords"],
                "Set the words of … on slide 2 of River: \u{201c}New / words\u{201d}.",
                "River, slide 2: … now says \"New / words\".",
                |bench| bench.edited == [RIVER] && sp_model::to_song_text(river(bench)).contains("New\nwords"),
            ),
            (
                &["slide", "style", "River", "all", "size=90"],
                "Change … on 3 slides of River: ….",
                "River, every slide: ….",
                |bench| bench.edited == [RIVER],
            ),
            (
                &["slide", "frame", "River", "1", "1", "x=100", "y=100", "w=800", "h=400"],
                "Put … on slide 1 of River at x=100 y=100 w=800 h=400.",
                "River, slide 1: … at x=100 y=100 w=800 h=400.",
                |bench| slide(bench, 1).objects[0].frame.is_some_and(|frame| frame.x == 100.0 && frame.w == 800.0),
            ),
            (
                &["slide", "link", "River", "2", "1", "show-when", "speaker"],
                "… on slide 2 of River follows show-when speaker.",
                "River, slide 2: … follows show-when speaker.",
                |bench| bench.edited == [RIVER] && link_words(&slide(bench, 2).objects[0]) == ["show-when speaker"],
            ),
            (
                &["slide", "link", "River", "all", "1", "show-when", "speaker"],
                "… on 3 slides of River follows show-when speaker.",
                "River, every slide: … follows show-when speaker.",
                |bench| (1..=3).all(|n| link_words(&slide(bench, n).objects[0]) == ["show-when speaker"]),
            ),
            (
                &["slide", "add", "River", "after", "1", "New\\nslide"],
                "Add slide 2 to River, with the words given.",
                "River: added slide 2.",
                |bench| bench.put == [RIVER] && river(bench).slide_count() == 4,
            ),
            (
                &["slide", "add", "River", "--blank"],
                "Add slide 4 to River, empty and laid out like the one before it.",
                "River: added slide 4.",
                |bench| river(bench).slide_count() == 4,
            ),
            (
                &["slide", "add", "River", "group", "Bridge", "--media", "Sunrise.jpg"],
                "Add slide 4 to River, which shows Sunrise.jpg. It starts the group Bridge.",
                "River: added slide 4, which shows Sunrise.jpg.",
                |bench| river(bench).slide(3).is_some_and(|(group, _)| group.name == "Bridge"),
            ),
            (&["slide", "delete", "River", "2"], "Delete slide 2 of River.", "River: deleted slide 2.", |bench| {
                river(bench).slide_count() == 2
            }),
            (
                &["slide", "delete", "River", "1,3"],
                "Delete 2 slides of River: 1, 3.",
                "River: deleted slides 1 and 3.",
                |bench| river(bench).slide_count() == 1,
            ),
            (
                &["slide", "duplicate", "River", "2"],
                "Copy slide 2 of River; the copy goes after it.",
                "River: copied slide 2 after it.",
                |bench| river(bench).slide_count() == 4,
            ),
            (
                &["slide", "duplicate", "River", "1-2"],
                "Copy 2 slides of River (1, 2); the copies go after slide 2.",
                "River: copied slides 1 and 2 after slide 2.",
                |bench| river(bench).slide_count() == 5,
            ),
            (
                &["slide", "move", "River", "3", "to", "1"],
                "Move slide 3 of River to place 1.",
                "River: moved slide 3 to 1….",
                |bench| {
                    sp_model::to_song_text(river(bench)).find("Three")
                        < sp_model::to_song_text(river(bench)).find("One")
                },
            ),
            (
                &["slide", "move", "River", "2", "to", "2"],
                "Slide 2 of River is at place 2 already; it stays there.",
                "River: slide 2 is there already.",
                |bench| bench.put == [RIVER],
            ),
            (
                &["slide", "move", "River", "2,3", "to", "1"],
                "Move 2 slides of River (2, 3) together to place 1.",
                "River: moved slides 2 and 3 to 1.",
                |bench| {
                    sp_model::to_song_text(river(bench)).find("Two") < sp_model::to_song_text(river(bench)).find("One")
                },
            ),
            (
                &["slide", "move", "River", "1-3", "to", "1"],
                "3 slides of River (1, 2, 3) are at place 1 already: nothing changes.",
                "River: slides 1, 2 and 3 are there already.",
                |bench| bench.put.is_empty(),
            ),
            (
                &["slide", "group", "River", "2", "Bridge"],
                "Slide 2 of River starts the group Bridge.",
                "River: slide 2 starts the group Bridge.",
                |bench| river(bench).slide(1).is_some_and(|(group, _)| group.name == "Bridge"),
            ),
            (
                &["slide", "label", "River", "2", "Ending"],
                "Label slide 2 of River Ending.",
                "River: slide 2: label Ending.",
                |bench| slide(bench, 2).label.as_deref() == Some("Ending"),
            ),
            (
                &["slide", "notes", "River", "2", "Slow\\ndown"],
                "Set the notes of slide 2 of River.",
                "River: slide 2: notes set.",
                |bench| slide(bench, 2).notes.as_deref() == Some("Slow\ndown"),
            ),
            (
                &["slide", "disable", "River", "2"],
                "Switch slide 2 of River off: it is passed over.",
                "River: slide 2 off (passed over).",
                |bench| !slide(bench, 2).enabled,
            ),
            (
                &["slide", "enable", "River", "2", "--yes"],
                "Switch slide 2 of River on: it is shown.",
                "River: slide 2 on (shown).",
                |bench| slide(bench, 2).enabled,
            ),
            (
                &["slide", "checked", "River", "2"],
                "Slide 2 of River has nothing to check.",
                "River: slide 2 had nothing to check.",
                |bench| slide(bench, 2).check.is_none(),
            ),
            (
                &["slide", "hotkey", "River", "2", "a"],
                "Give slide 2 of River the hot key A.",
                "River: slide 2: hot key A.",
                |bench| slide(bench, 2).hot_key == Some('A'),
            ),
            (
                &["slide", "transition", "River", "2", "dissolve", "1"],
                "Set the transition of slide 2 of River: Dissolve 1.0s.",
                "River: slide 2's transition: Dissolve 1.0s.",
                |bench| slide(bench, 2).transition.is_some_and(|made| made.seconds == 1.0),
            ),
            (
                &["slide", "go-next", "River", "2", "8"],
                "Slide 2 of River goes on to the next by itself after 8 seconds.",
                "River: slide 2: goes to the next after 8 seconds.",
                |bench| slide(bench, 2).advance == Some(8.0),
            ),
            (&["slide", "template", "River", "2", template.as_str()], drawn.0.as_str(), drawn.1.as_str(), |bench| {
                slide(bench, 2).template.is_some()
            }),
            (
                &["slide", "media", "River", "2", "Sunrise.jpg"],
                "Show Sunrise.jpg behind slide 2 of River.",
                "River: slide 2 shows Sunrise.jpg behind it.",
                |bench| slide(bench, 2).actions.iter().any(|action| matches!(action, ShowAction::Media { .. })),
            ),
            (
                &["slide", "macro", "River", "2", "Start"],
                "Slide 2 of River runs the macro Start when it goes on screen.",
                "River: slide 2 runs the macro Start when it goes on screen.",
                |bench| slide(bench, 2).macros == [bench.state.macros[0].id],
            ),
            (
                &["slide", "timer", "River", "2", "Countdown"],
                "Slide 2 of River starts the timer Countdown when it goes on screen.",
                "River: slide 2 starts the timer Countdown when it goes on screen.",
                |bench| !slide(bench, 2).actions.is_empty(),
            ),
            (
                &["slide", "web", "River", "2", "example.org"],
                "Slide 2 of River shows the web page https://example.org.",
                "River: slide 2 shows the web page https://example.org.",
                |bench| slide(bench, 2).objects.iter().any(|object| matches!(object.kind, ObjectKind::Web { .. })),
            ),
            (
                &["slide", "web", "River", "2", "off"],
                "Take the web page off slide 2 of River.",
                "River: slide 2 has no web page.",
                |bench| bench.put == [RIVER],
            ),
            (&["view", "words", "River"], "Open Edit Words on River.", "Editing the words of River.", |bench| {
                bench.state.reflow.as_ref().is_some_and(|(song, words)| *song == RIVER && words.contains("Three"))
                    && bench.put.is_empty()
                    && bench.edited.is_empty()
            }),
        ];
        let mut ids = std::collections::BTreeSet::new();
        for (words, said, reply, done) in rows {
            let mut bench = a_bench();
            let parsed = parsed(words);
            ids.insert(parsed.spec.id);
            let before = seen(&bench);
            let planned = plan_on(&bench, &parsed).unwrap_or_else(|why| panic!("{words:?}: {why}"));
            assert_eq!(seen(&bench), before, "{words:?}: the plan changed nothing");
            assert!(fits(&planned.words(), said), "{words:?}: {}", planned.words());
            let data = planned.data();
            assert!(data["song"]["rev"].is_string(), "{words:?}: {data}");
            let predicted = planned.changed();
            let songs = bench.show.presentations().to_vec();
            let command = parsed.spec.words[0];
            let answer =
                apply_on(&mut bench, planned, command).unwrap_or_else(|Refusal(why)| panic!("{words:?}: {why:?}"));
            assert!(answer.ok, "{words:?}");
            assert!(fits(&answer.text, reply), "{words:?}: {}", answer.text);
            assert!(done(&bench), "{words:?}: {}", seen(&bench));
            same_but_made(&predicted, &named(&answer, &songs, &bench), words);
        }
        let on: std::collections::BTreeSet<&str> = crate::commands::catalog::CATALOG
            .iter()
            .filter(|spec| spec.run.is_some())
            .filter(|spec| spec.id.starts_with("slide.") || spec.id.starts_with("view."))
            .map(|spec| spec.id)
            .collect();
        assert_eq!(ids, on, "each slide row on plan and apply is tried here");
    }

    /// A change that makes a slide names its song without the revision it will have: the new
    /// slide's id, part of it, is made only as it is put. A copy is named without its id.
    #[test]
    fn a_plan_that_makes_a_slide_leaves_out_what_only_the_real_call_knows() {
        let bench = a_bench();
        let added = plan_on(&bench, &parsed(&["slide", "add", "River", "More"])).expect("planned").changed();
        assert_eq!(added, [json!({"kind": "song", "id": river(&bench).id.to_string(), "title": "River"})]);
        let copied = plan_on(&bench, &parsed(&["slide", "duplicate", "River", "1,2"])).expect("planned").changed();
        assert_eq!(copied.len(), 3, "{copied:?}");
        assert!(copied[..2].iter().all(|made| made["made"] == true && made.get("id").is_none()), "{copied:?}");
        // One that makes nothing names the revision.
        let labelled = plan_on(&bench, &parsed(&["slide", "label", "River", "1", "End"])).expect("planned").changed();
        assert!(labelled[0]["rev"].is_string(), "{labelled:?}");
    }

    /// A refusal is the command's own, in the order its handler found them, and leaves all as it
    /// was.
    #[test]
    fn a_refused_slide_plan_is_the_commands_own_refusal_and_changes_nothing() {
        let bench = a_bench();
        let before = seen(&bench);
        for (words, refused) in [
            (&["slide", "text", "River"][..], "slide text SONG N [OBJECT] WORDS"),
            (&["slide", "text", "Nowhere", "1", "Words"], "Nowhere"),
            (&["slide", "text", "River", "9", "Words"], "Slide numbers go from 1 to 3."),
            (&["slide", "text", "River", "1", "9", "Words"], "Object numbers on this slide go from 1 to 1."),
            (&["slide", "style", "River", "1"], STYLE_USAGE),
            (&["slide", "style", "River", "1", "--chars", "1-2"], STYLE_USAGE),
            (&["slide", "style", "River", "1", "size=nine"], "size"),
            (&["slide", "frame", "River", "1", "1"], FRAME_USAGE),
            (&["slide", "add", "River"], "slide add SONG [after N]"),
            (&["slide", "add", "River", "--blank", "Words"], "slide add SONG [after N]"),
            // The media item is looked for before the song, as the handler looked.
            (&["slide", "add", "Nowhere", "--media", "Dawn.jpg"], "Dawn.jpg"),
            (&["slide", "add", "Nowhere", "Words"], "Nowhere"),
            (&["slide", "add", "River", "after", "9", "Words"], "9"),
            (&["slide", "delete", "River", "9"], "9"),
            (&["slide", "delete", "River", "2,9"], "River has 3 slides; nothing was changed."),
            (&["slide", "move", "River", "1", "to", "9"], "River has 3 slides; there is no place 9."),
            (&["slide", "move", "River", "1", "to", "x"], "slide move SONG N to M"),
            (&["slide", "move", "River", "1,2", "to", "x"], "(N: one slide, or several: 1,3,5, 2-4, #ID…)"),
            (
                &["slide", "move", "River", "1,2", "to", "3"],
                "River has 3 slides; 2 slides moved together go at 1 to 2.",
            ),
            (&["slide", "group", "River", "2"], "slide group SONG N NAME"),
            (&["slide", "enable", "River"], "Which song and slide? (SONG N)"),
            (&["slide", "enable", "Nowhere", "1"], "Nowhere"),
            (&["slide", "hotkey", "River", "2", "ab"], "A hot key is one letter or digit, not ab."),
            (
                &["slide", "go-next", "River", "2", "0"],
                "Go to Next takes a number of seconds from 1 to 3600, or none, not 0.",
            ),
            (&["slide", "transition", "River", "2"], "slide transition SONG N KIND [SECONDS] | none"),
            (&["slide", "transition", "River", "2", "wobble"], "wobble isn't a transition."),
            // The song is found before the template.
            (&["slide", "template", "Nowhere", "2", "Nope"], "Nowhere"),
            (&["slide", "template", "River", "2", "Nope"], "or auto."),
            (&["slide", "media", "Nowhere", "2", "Dawn.jpg"], "Dawn.jpg"),
            (&["slide", "macro", "Nowhere", "2", "Nope"], "Nope"),
            (&["slide", "timer", "River", "2"], "slide timer SONG N TIMER|none"),
            (&["slide", "web", "River", "2"], "slide web SONG N URL|off"),
            (&["slide", "web", "River", "2", "http://example.org"], "isn't an address SoftPresenter shows"),
            (&["view", "words", "Nowhere"], "Nowhere"),
        ] {
            let why = plan_on(&bench, &parsed(words)).expect_err("refused");
            assert!(why.contains(refused), "{words:?}: {why}");
            assert_eq!(seen(&bench), before, "{words:?}");
        }
        // A usage line is refused as `usage`, as the handler's was.
        let usage = Refusal::of("slide group SONG N NAME".to_owned(), "slide");
        assert_eq!(usage.0.code.as_deref(), Some("usage"));
    }

    /// A plan carried out once its song has changed, or gone, is refused (`changed`), and
    /// nothing is changed.
    #[test]
    fn a_slide_plan_carried_out_after_its_song_changed_is_refused() {
        let refused = |bench: &mut Bench, planned: Planned| -> (Value, String) {
            let before = seen(bench);
            let Err(Refusal(reply)) = apply_on(bench, planned, "slide") else { panic!("carried out") };
            assert_eq!(reply.code.as_deref(), Some("changed"), "{}", reply.text);
            assert_eq!(seen(bench), before, "nothing changed");
            (reply.data["moved"].clone(), reply.text)
        };
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["slide", "delete", "River", "2"])).expect("planned");
        let other = Presentation { loops: true, ..river(&bench).clone() };
        bench.show.replace_presentation(RIVER, Arc::new(other));
        let (moved, text) = refused(&mut bench, planned);
        assert_eq!(moved, json!(["song"]));
        assert_eq!(text, "River changed since this was planned, so nothing was done. Look again, then try once more.");
        // Deleted since.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["view", "words", "River"])).expect("planned");
        bench.state.removed_songs.push(RIVER);
        assert_eq!(refused(&mut bench, planned).0, json!(["song"]));
    }

    /// A song whose file changed outside the app is read again as it is carried out, as finding
    /// it by its name always read it, and the change is worked out again from what was read.
    #[test]
    fn a_slide_plan_is_worked_out_again_from_a_song_read_again() {
        let mut bench = a_bench();
        let longer =
            sp_model::parse_song_text("River", "[Intro]\nZero\n\n[Verse 1]\nOne\n\n[Chorus]\nTwo\n\n[Verse 2]\nThree");
        bench.outside.push((RIVER, Arc::new(Presentation { id: river(&bench).id, ..longer })));
        let planned = plan_on(&bench, &parsed(&["slide", "delete", "River", "4"])).expect_err("River has 3 slides");
        assert!(planned.contains("4"), "{planned}");
        let planned = plan_on(&bench, &parsed(&["slide", "delete", "River", "3"])).expect("planned");
        let answer = apply_on(&mut bench, planned, "slide").expect("carried out");
        assert_eq!(answer.text, "River: deleted slide 3.");
        assert_eq!(bench.read_again, [RIVER]);
        let text = sp_model::to_song_text(river(&bench));
        assert!(
            text.contains("Zero") && text.contains("One") && !text.contains("Two") && text.contains("Three"),
            "{text}"
        );
    }

    /// What is found in the song or its theme is found in them as read again: a template by its
    /// name in the theme the file now names, a transition's direction from the slide as it now
    /// is, and a place the song no longer has is refused.
    #[test]
    fn a_name_in_a_slide_change_is_found_in_the_song_as_read_again() {
        let mut bench = a_bench();
        let name = bench.theme.templates[0].name.clone();
        let was = bench.theme.templates[0].id;
        let mut other = Theme::builtin();
        other.templates[0].id = Uuid::from_u128(77);
        bench.outside_theme = Some(Arc::new(other));
        bench.outside.push((RIVER, Arc::new(Presentation { loops: true, ..river(&bench).clone() })));
        let planned = plan_on(&bench, &parsed(&["slide", "template", "River", "2", &name])).expect("planned");
        assert_eq!(planned.data()["template"]["id"], was.to_string());
        apply_on(&mut bench, planned, "slide").expect("carried out");
        assert_eq!(slide(&bench, 2).template, Some(Uuid::from_u128(77)), "the template of the theme it has now");

        let push =
            |direction: &str| parse_transition(&["push".to_owned(), direction.to_owned()], None).expect(direction);
        let mut bench = a_bench();
        let mut file = river(&bench).clone();
        file.transition = push("top");
        bench.outside.push((RIVER, Arc::new(file)));
        let planned = plan_on(&bench, &parsed(&["slide", "transition", "River", "2", "push"])).expect("planned");
        apply_on(&mut bench, planned, "slide").expect("carried out");
        assert_eq!(slide(&bench, 2).transition.map(|made| made.direction), push("top").map(|made| made.direction));

        let mut bench = a_bench();
        let shorter = river(&bench).without_slide(2).expect("two slides");
        bench.outside.push((RIVER, Arc::new(shorter)));
        let planned = plan_on(&bench, &parsed(&["slide", "move", "River", "1", "to", "3"])).expect("planned");
        let Refusal(refused) = apply_on(&mut bench, planned, "slide").expect_err("no place 3 any more");
        assert_eq!(refused.text, "River has 2 slides; there is no place 3.");
        assert!(bench.put.is_empty());
    }

    /// Edit Words with no song named opens on the song the window shows, as it always did, when
    /// that song is the only one and was deleted; named, a deleted song's plan is refused.
    #[test]
    fn edit_words_opens_on_the_song_shown_though_it_was_deleted() {
        let mut bench = a_bench();
        let named = plan_on(&bench, &parsed(&["view", "words", "Amazing Grace"])).expect("planned");
        bench.state.removed_songs.push(AMAZING);
        assert!(apply_on(&mut bench, named, "view").is_err());
        let shown = plan_on(&bench, &parsed(&["view", "words"])).expect("planned");
        apply_on(&mut bench, shown, "view").expect("carried out");
        assert!(bench.state.reflow.is_some());
    }

    /// A slide on screen: a change to its objects shows there at once only with Live Edit on, and
    /// else waits for it to be shown again, as the Edit view's does; any other change shows at
    /// once, and a slide the song no longer has at its place comes off. The plan says which.
    #[test]
    fn a_slide_plan_says_what_the_screens_do_and_live_edit_is_followed() {
        let on_screen = |live_edit: bool| {
            let mut bench = a_bench();
            bench.state.live_edit = live_edit;
            bench.show.apply(Command::GoTo(sp_engine::SlideRef { presentation: RIVER, slide: 2 }));
            assert!(bench.show.live().is_some(), "River's slide 3 on screen");
            bench
        };
        let held = crate::object_cli::HELD_OFF_SCREENS;
        for (live_edit, word, then) in [(false, "when_shown", true), (true, "now", false)] {
            let mut bench = on_screen(live_edit);
            let planned = plan_on(&bench, &parsed(&["slide", "text", "River", "3", "Again"])).expect("planned");
            assert_eq!(planned.data()["on_screen"], word);
            assert!(planned.words().ends_with(if live_edit {
                "It is on the screens, which show the change at once."
            } else {
                "It is on the screens, which show the change when the slide is next shown (Live Edit is off)."
            }));
            let answer = apply_on(&mut bench, planned, "slide").expect("carried out");
            assert_eq!(answer.text.ends_with(held), then, "{}", answer.text);
            // A label after it: the slide kept on screen as it was stays so.
            let shown = bench.show.live_slide().map(|(_, slide)| slide.clone());
            let planned = plan_on(&bench, &parsed(&["slide", "label", "River", "3", "End"])).expect("planned");
            assert_eq!(planned.data()["on_screen"], word);
            apply_on(&mut bench, planned, "slide").expect("carried out");
            let kept = bench.show.live_slide().map(|(_, slide)| slide.clone()) == shown;
            assert_eq!(kept, !live_edit, "the slide on screen");
        }
        // Another slide's objects: the screens show what they did.
        let bench = on_screen(false);
        let planned = plan_on(&bench, &parsed(&["slide", "text", "River", "1", "Again"])).expect("planned");
        assert_eq!(planned.data()["on_screen"], Value::Null);
        // The slide on screen deleted: none is at its place any more.
        let mut bench = on_screen(false);
        let planned = plan_on(&bench, &parsed(&["slide", "delete", "River", "3"])).expect("planned");
        assert_eq!(planned.data()["on_screen"], "taken_off");
        apply_on(&mut bench, planned, "slide").expect("carried out");
        assert!(bench.show.live().is_none(), "taken off");
        // A label: shown at once.
        let bench = on_screen(false);
        let planned = plan_on(&bench, &parsed(&["slide", "label", "River", "1", "End"])).expect("planned");
        assert_eq!(planned.data()["on_screen"], "now");
    }

    /// Edit Words opened again on a song whose words are being typed keeps them; words left for it
    /// come back. The plan says which.
    #[test]
    fn edit_words_says_which_words_it_opens_with() {
        let mut bench = a_bench();
        bench.state.reflow = Some((RIVER, "Typed".to_owned()));
        let planned = plan_on(&bench, &parsed(&["view", "words", "River"])).expect("planned");
        assert_eq!(planned.data()["opens"], "typing");
        assert!(planned.changed().is_empty());
        apply_on(&mut bench, planned, "view").expect("carried out");
        assert_eq!(bench.state.reflow, Some((RIVER, "Typed".to_owned())));
        // Another song's words left typed, then this one's back.
        let mut bench = a_bench();
        bench.state.reflow = Some((AMAZING, "Typed for Amazing".to_owned()));
        let planned = plan_on(&bench, &parsed(&["view", "words"])).expect("planned");
        assert_eq!(planned.data()["song"]["title"], "Amazing Grace", "the song shown in the window");
        assert_eq!(planned.data()["opens"], "typing");
        let planned = plan_on(&bench, &parsed(&["view", "words", "River"])).expect("planned");
        assert_eq!(planned.data()["opens"], "own");
        apply_on(&mut bench, planned, "view").expect("carried out");
        let planned = plan_on(&bench, &parsed(&["view", "reflow", "Amazing Grace"])).expect("planned");
        assert_eq!(planned.data()["opens"], "left");
        assert!(planned.words().ends_with("The words left typed for it come back."), "{}", planned.words());
        apply_on(&mut bench, planned, "view").expect("carried out");
        assert_eq!(bench.state.reflow, Some((AMAZING, "Typed for Amazing".to_owned())));
    }
}
