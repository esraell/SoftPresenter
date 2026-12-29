//! Commands carried out in two halves, which their row names (`Spec::run`): a plan, then that
//! plan carried out.
//!
//! The plan finds what the command would change, from the app as it is, and changes nothing:
//! which playlist, which items, where to. It says so in words for a person ([`Plan::words`])
//! and as data for a program ([`Plan::data`]), and keeps what it was found against. Carrying it
//! out ([`Run::apply`]) changes only what the plan found, and refuses it (`changed`) when any of
//! that has moved since, rather than changing whatever is at the same places now.
//!
//! [`App::perform`] is how a row on plan and apply is carried out, whoever sends it.
//! `control()`, which `sp`, the remote pages, the Stream Deck and the assistants all reach,
//! hands every such row to it ([`planned`]) before any handler of their words. The playlist,
//! song, library and slide rows have no other arm, nor do the object rows that change something but
//! `object add … media`. The media handlers carry out the same plans
//! for the words none of their rows fits (`audio stop now`, `backdrop none`), through
//! `App::media_now`, so both answer alike. The show's handlers, and those of the live values, the
//! outputs, Remote Control and the updater, keep theirs for the words none of their rows on plan
//! fits (`next zzz`, `first --aim 2`: refused with how the command is used, as ever) and for the
//! rows not on plan yet (`go --aim`, `words show`, `announce SONG`, `output test`, `remote on`…);
//! a move either way is made by the same functions (`App::carry_out_step`, `App::go_song`,
//! `App::show_slide`…), so there is one way of making it. A dry run of a row on plan answers
//! from its plan (`control::dry`), with the refusals the real call gives.
//!
//! An area plugs in with a [`Run`] on each of its rows and a variant of [`Step`] for its plans.
//! The rows on plan and apply, and those not yet, are counted by the test below.

use std::sync::LazyLock;

use serde_json::Value;

use super::catalog::CATALOG;
use super::resolve::{Parsed, begins, resolve};
use crate::By;
use crate::control::Reply;

/// A row's two halves.
#[derive(Clone, Copy)]
pub struct Run {
    /// What the command would change, found from the app as it is; nothing is changed. A
    /// refusal is the one the command always gave, with its code.
    pub plan: fn(&crate::App, &Parsed) -> Result<Plan, Refusal>,
    /// The plan carried out, as sent by `By`, and its reply; refused when what it was found
    /// against has moved since.
    pub apply: fn(&mut crate::App, Plan, &By) -> Outcome,
}

impl std::fmt::Debug for Run {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Run")
    }
}

/// What a command would change, all of it found.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The row it was made for.
    pub id: &'static str,
    /// The change, in its area's own terms.
    pub step: Step,
}

/// A plan's change, by area.
#[derive(Clone, Debug)]
pub enum Step {
    Playlist(super::playlists::Planned),
    Show(Box<super::show::Planned>),
    Song(super::songs::Planned),
    SongMade(super::songs_made::Planned),
    Tidy(crate::tidy_cli::Planned),
    Slides(super::slides::Planned),
    Object(super::object_rows::Planned),
    Settings(super::settings::Planned),
    Media(super::media::Planned),
    Timer(super::timers::Planned),
    Message(super::messages::Planned),
    Macro(super::macros::Planned),
    Screen(super::screens::Planned),
    Bible(super::bible::Planned),
    Prop(super::props::Planned),
    Stage(super::stage::Planned),
    Theme(super::themes::Planned),
    Values(super::values::Planned),
    Updates(super::updates::Planned),
    Remote(super::remote::Planned),
}

impl Plan {
    /// What it would do, in words for a person, in the window's language (`tf`): "Remove 2
    /// items from Sunday: Amazing Grace, How Great." The control socket puts a reply's text back
    /// into English for scripts (`i18n::english_of`), but not these words in `data.plan`.
    pub fn words(&self) -> String {
        match &self.step {
            Step::Playlist(planned) => planned.words(),
            Step::Show(planned) => planned.words(),
            Step::Song(planned) => planned.words(),
            Step::SongMade(planned) => planned.words(),
            Step::Tidy(planned) => planned.words(),
            Step::Slides(planned) => planned.words(),
            Step::Object(planned) => planned.words(),
            Step::Settings(planned) => planned.words(),
            Step::Media(planned) => planned.words(),
            Step::Timer(planned) => planned.words(),
            Step::Message(planned) => planned.words(),
            Step::Macro(planned) => planned.words(),
            Step::Screen(planned) => planned.words(),
            Step::Bible(planned) => planned.words(),
            Step::Prop(planned) => planned.words(),
            Step::Stage(planned) => planned.words(),
            Step::Theme(planned) => planned.words(),
            Step::Values(planned) => planned.words(),
            Step::Updates(planned) => planned.words(),
            Step::Remote(planned) => planned.words(),
        }
    }

    /// The same for a program: what it acts on, and details of the change.
    pub fn data(&self) -> Value {
        match &self.step {
            Step::Playlist(planned) => planned.data(),
            Step::Show(planned) => planned.data(),
            Step::Song(planned) => planned.data(),
            Step::SongMade(planned) => planned.data(),
            Step::Tidy(planned) => planned.data(),
            Step::Slides(planned) => planned.data(),
            Step::Object(planned) => planned.data(),
            Step::Settings(planned) => planned.data(),
            Step::Media(planned) => planned.data(),
            Step::Timer(planned) => planned.data(),
            Step::Message(planned) => planned.data(),
            Step::Macro(planned) => planned.data(),
            Step::Screen(planned) => planned.data(),
            Step::Bible(planned) => planned.data(),
            Step::Prop(planned) => planned.data(),
            Step::Stage(planned) => planned.data(),
            Step::Theme(planned) => planned.data(),
            Step::Values(planned) => planned.data(),
            Step::Updates(planned) => planned.data(),
            Step::Remote(planned) => planned.data(),
        }
    }

    /// Each thing it would make, change or remove, from the app as it is now, as the real
    /// call's reply names them in `data.changed`, but for what only the real call can know (a
    /// new item's id).
    pub fn changed(&self, app: &crate::App) -> Vec<Value> {
        match &self.step {
            Step::Playlist(planned) => {
                app.running.as_ref().map(|running| planned.changed(&running.home_state.services)).unwrap_or_default()
            }
            // A live move keeps nothing (`data.changed` names no song, playlist or screen).
            Step::Show(_) => Vec::new(),
            Step::Song(planned) => planned.changed(app),
            Step::SongMade(planned) => planned.changed(),
            Step::Tidy(planned) => planned.changed(app),
            Step::Slides(planned) => planned.changed(),
            Step::Object(planned) => planned.changed(),
            Step::Settings(planned) => planned.changed(),
            // A media bin delete names what it takes out; nothing else here keeps a revision.
            Step::Media(planned) => planned.changed(),
            Step::Screen(planned) => planned.changed(),
            // Kept, but not among the things `data.changed` names.
            Step::Timer(_) | Step::Message(_) | Step::Macro(_) | Step::Bible(_) => Vec::new(),
            // A prop has no revision: `data.changed` never names one.
            Step::Prop(_) => Vec::new(),
            Step::Stage(planned) => planned.changed(),
            Step::Theme(planned) => planned.changed(),
            Step::Values(planned) => planned.changed(app),
            // The updater, Remote Control's devices and a room's box aren't things with a
            // revision: their replies name none.
            Step::Updates(_) | Step::Remote(_) => Vec::new(),
        }
    }

    /// Whether the reply names what changed even when nothing does (`value set-many`: `[]`).
    pub fn always_names_changes(&self) -> bool {
        self.id == "value.set-many"
    }
}

/// A command refused with nothing changed: its reply, with its code (`not_found`, `ambiguous`,
/// `usage`, `changed`, `failed`), as the real call gives it.
#[derive(Clone, Debug)]
pub struct Refusal(pub Reply);

impl Refusal {
    /// A refusal in words, as a handler gives it: with the code its finding noted, else `usage`
    /// for the command's usage line, else `failed` (`control::refusal_of`).
    pub fn of(text: String, command: &str) -> Refusal {
        Refusal(crate::control::refusal_of(text, command))
    }

    /// The refusal of a plan whose thing (`what`, by name) isn't as the plan found it: `changed`,
    /// with `data.moved` naming the `part` to look at again.
    pub fn moved(part: &str, what: &str) -> Refusal {
        let text = crate::i18n::tf(
            "control.plan.moved",
            "{what} changed since this was planned, so nothing was done. Look again, then try once more.",
            &[("what", what)],
        );
        Refusal::moved_as(part, text)
    }

    /// As [`Refusal::moved`], in words of its own.
    pub fn moved_as(part: &str, text: String) -> Refusal {
        let mut reply = Reply::refused(super::codes::Code::Changed, text);
        reply.put("moved", serde_json::json!([part]));
        Refusal(reply)
    }
}

/// A plan carried out: its reply, or its refusal.
pub type Outcome = Result<Reply, Refusal>;

/// The first words of the rows on plan and apply, found once.
static FIRST_WORDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut words: Vec<&str> =
        CATALOG.iter().filter(|spec| spec.run.is_some()).filter_map(|spec| spec.words.first().copied()).collect();
    words.sort_unstable();
    words.dedup();
    words
});

/// The row these words are, when it is on plan and apply, read as `control()` reads them: a
/// playlist order sent last (`--rev REV`, `control::playlist_order_words`), which `control()`
/// checks before it carries anything out, is taken off. `typed` keeps the words as sent.
///
/// `control()` asks this of every command, so words whose first is no such row's go no further
/// than that word.
pub(crate) fn planned(sent: &[String]) -> Option<Parsed> {
    let first = sent.first()?.to_lowercase();
    if !FIRST_WORDS.iter().any(|word| begins(&first, word)) {
        return None;
    }
    let (words, _) = crate::control::playlist_order_words(sent);
    let mut parsed = resolve(words).filter(|parsed| parsed.spec.run.is_some())?;
    parsed.typed = sent.to_vec();
    Some(parsed)
}

impl crate::App {
    /// Carries out a row on plan and apply (`id`, its words in `parsed`): its plan, then that
    /// plan, as sent by `by`, which the history keeps with what it changes so it is undone as
    /// that sender's. Its reply, or the refusal of either half. `control()` calls it for every
    /// such row, with the sender its caller has set, and goes on to do what it does for every
    /// command: the revisions of what changed in the reply, and the window drawn again; its
    /// caller logs it, keeps what it took out in the history and tells the pages.
    pub(crate) fn perform(&mut self, id: &str, parsed: &Parsed, by: By) -> Reply {
        let Some(run) = parsed.spec.run.filter(|_| parsed.spec.id == id) else {
            return Reply::failed(format!("{id} isn't carried out by plan and apply."));
        };
        self.songs_found.replace(Some(Vec::new()));
        let mut planned = (run.plan)(self, parsed);
        let found = self.songs_found.take().unwrap_or_default();
        // Refused: a song it names whose file changed outside the app is read again, as finding
        // it by its name reads it, and the row planned once more (`songs::read_again_named`).
        if planned.is_err() && super::songs::read_again_named(self, parsed, &found) {
            planned = (run.plan)(self, parsed);
        }
        let plan = match planned {
            Ok(plan) => plan,
            Err(Refusal(reply)) => return reply,
        };
        let sender = std::mem::replace(&mut self.history.by, by.clone());
        let outcome = (run.apply)(self, plan, &by);
        self.history.by = sender;
        outcome.unwrap_or_else(|Refusal(reply)| reply)
    }

    /// [`App::perform`] for the row `control()` found its words to be ([`planned`]), sent by
    /// whoever its caller has the history keep.
    pub(crate) fn perform_planned(&mut self, planned: Option<&Parsed>) -> Reply {
        match planned {
            Some(parsed) => self.perform(parsed.spec.id, parsed, self.history.by.clone()),
            None => Reply::failed("Nothing to carry out."),
        }
    }
}

/// What the areas' own tests share.
#[cfg(test)]
pub(crate) mod tests_of {
    use crate::commands::resolve::{Parsed, resolve};

    /// The row these words are.
    pub fn resolved(words: &[&str]) -> Parsed {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        resolve(&words).unwrap_or_else(|| panic!("{words:?} is a row"))
    }

    /// The rows on plan and apply whose ids start so.
    pub fn area_on_plan(start: &str) -> std::collections::BTreeSet<&'static str> {
        crate::commands::catalog::CATALOG
            .iter()
            .filter(|spec| spec.run.is_some() && spec.id.starts_with(start))
            .map(|spec| spec.id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::catalog::{Access, Area, CATALOG};

    /// The rows on plan and apply, in the catalog's order.
    const ON_PLAN: &[&str] = &[
        "next",
        "previous",
        "first",
        "last",
        "next.aim",
        "previous.aim",
        "words.hide",
        "show-all",
        "hotkey",
        "continuous",
        "video.play",
        "video.pause",
        "video.restart",
        "video.seek",
        "video.loop",
        "video.mute",
        "video.end",
        "video.starts-at",
        "video.ends-at",
        "video.level-set",
        "media.next",
        "media.previous",
        "media.set",
        "stage.message",
        "stage.message-clear",
        "stage.layout",
        "stage.picture",
        "stage.frame",
        "stage.layout-new",
        "stage.layout-duplicate",
        "stage.layout-delete",
        "stage.layout-rename",
        "stage.layout-move",
        "test",
        "go",
        "select",
        "clear",
        "audience",
        "stage",
        "identify",
        "view",
        "media.delete",
        "media.move",
        "media.move-to",
        "media.input.rename",
        "media.input.mute",
        "backdrop.clear",
        "media-playlist.stop",
        "message.show",
        "message.hide",
        "prop.show",
        "prop.hide",
        "timer.start",
        "timer.stop",
        "timer.reset",
        "timer.new",
        "timer.set",
        "timer.rename",
        "timer.delete",
        "value.add",
        "value.edit",
        "value.set",
        "value.set-many",
        "value.clear",
        "value.next",
        "value.prev",
        "value.current",
        "value.remove",
        "source.add",
        "source.edit",
        "source.remove",
        "source.pause",
        "source.resume",
        "output.add-osc",
        "output.add-files",
        "output.add-webhook",
        "output.set",
        "output.remove",
        "output.pause",
        "output.resume",
        "message.new",
        "message.delete",
        "message.show-text",
        "prop.new",
        "prop.delete",
        "prop.rename",
        "prop.duplicate",
        "prop.move",
        "prop.set",
        "prop.link",
        "macro.new",
        "macro.add",
        "macro.remove",
        "macro.delete",
        "macro.step",
        "macro.move",
        "macro.startup",
        "announce.stop",
        "audio.pause",
        "audio.pause-set",
        "audio.stop",
        "audio.volume",
        "audio.mute",
        "audio.shuffle",
        "audio.through",
        "audio.crossfade",
        "audio.loop",
        "audio.seek",
        "audio.playlist.new",
        "audio.playlist.delete",
        "audio.playlist.use",
        "audio.playlist.rename",
        "audio.track.move",
        "audio.track.rename",
        "audio.track.remove",
        "media-playlist.new",
        "media-playlist.add",
        "media-playlist.remove",
        "media-playlist.off",
        "media-playlist.on",
        "media-playlist.seconds",
        "media-playlist.item-seconds",
        "media-playlist.announce",
        "media-playlist.follow",
        "media-playlist.follow-off",
        "media-playlist.delete",
        "voxlive.look-set",
        "voxlive.refresh",
        "canva.stop",
        "canva.divider",
        "timelychurch.check",
        "timelychurch.keep-mine",
        "timelychurch.disconnect",
        "mixer.connect",
        "mixer.disconnect",
        "mixer.allow",
        "mixer.ceiling-set",
        "mixer.automation",
        "mixer.follow-set",
        "mixer.follow-off",
        "mixer.follow-clear",
        "mixer.name",
        "mixer.link-set",
        "atem.connect",
        "atem.switch",
        "atem.disconnect",
        "atem.allow",
        "atem.forbid",
        "atem.keyer",
        "atem.cut",
        "atem.auto",
        "atem.program",
        "atem.preview",
        "atem.dsk",
        "atem.dsk-tie",
        "atem.dsk-sources",
        "atem.dsk-premultiplied",
        "atem.usk",
        "atem.macro-run",
        "atem.macro-stop",
        "atem.label",
        "atem.stream",
        "atem.record",
        "atem.audio-set",
        "bible.rows-set",
        "bible.view-set",
        "bible.books-set",
        "bible.language-set",
        "bible.install",
        "bible.remove",
        "song.new",
        "song.new-file",
        "song.new-words",
        "song.new-blank",
        "song.new-into",
        "library.open",
        "song.delete",
        "playlist.open",
        "playlist.add",
        "playlist.new",
        "playlist.rename",
        "playlist.delete",
        "playlist.remove",
        "playlist.move",
        "playlist.move-in-list",
        "playlist.header",
        "playlist.media",
        "playlist.media-playlist",
        "playlist.placeholder",
        "playlist.fill",
        "library.new",
        "library.rename",
        "library.delete",
        "library.move",
        "library.add",
        "library.remove",
        "library.tidy-apply",
        "song.rename",
        "song.duplicate",
        "song.theme",
        "song.transition",
        "song.info-set",
        "song.words",
        "song.loop",
        "song.steps",
        "song.arrangement.use",
        "song.arrangement.set",
        "song.arrangement.delete",
        "song.arrangement.chorus-after",
        "catalog.add",
        "catalog.use-newer",
        "catalog.keep-mine",
        "theme.main",
        "theme.duplicate",
        "theme.rename",
        "theme.delete",
        "theme.box",
        "theme.template",
        "theme.template-add",
        "theme.template-duplicate",
        "theme.template-copy-to",
        "theme.template-delete",
        "theme.template-rename",
        "theme.template-move",
        "theme.link",
        "version.add",
        "version.rename",
        "version.remove",
        "version.use",
        "version.off",
        "version.keep",
        "playlist.item-show-with",
        "song.text-file",
        "song.keep",
        "slide.text",
        "slide.style",
        "slide.frame",
        "slide.add",
        "slide.add-blank",
        "slide.add-media",
        "slide.delete",
        "slide.duplicate",
        "slide.move",
        "slide.group",
        "slide.label",
        "slide.notes",
        "slide.enable",
        "slide.disable",
        "slide.checked",
        "slide.hotkey",
        "slide.transition",
        "slide.go-next",
        "slide.template",
        "slide.media",
        "slide.macro",
        "slide.timer",
        "slide.web",
        "slide.web-off",
        "slide.link",
        "object.add",
        "object.add-web",
        "object.set",
        "object.set-url",
        "object.delete",
        "object.duplicate",
        "object.order",
        "object.rename",
        "object.hide",
        "object.lock",
        "object.build",
        "screen.add",
        "screen.add-ndi",
        "screen.set",
        "screen.set-ndi",
        "screen.voxlive",
        "screen.delete",
        "settings.set",
        "settings.set-language",
        "keys.set",
        "keys.add",
        "keys.remove",
        "keys.reset",
        "keys.layout",
        "keys.click",
        "view.words",
        "update.agree",
        "update.cancel",
        "update.daily",
        "notices.seen",
        "notices.clear",
        "reports.reset-id",
        "remote.password",
        "remote.forget",
        "remote.disconnect",
        "remote.pair",
        "remote.pair-read",
        "remote.pair-main",
        "remote.pair-off",
        "remote.overlays-pair",
        "remote.overlays-pair-off",
        "remote.overlays-logo-off",
        "room.detach",
        "mirror.name",
        "mirror.ask",
        "mirror.stop",
    ];

    /// The rows that change something and aren't on plan and apply yet, by area. A row added
    /// that changes something, and isn't, raises its area's count: this test then fails until
    /// the count is raised by hand, so the gap can't grow unseen. Each area brought onto plan
    /// and apply lowers it. (Rows that only read have nothing to plan; they are counted, not
    /// held.)
    const NOT_YET: &[(Area, usize)] = &[
        // `go --aim` and `playlist go`: a passage is opened through the Bible shelf (`&mut`) to
        // find its slide. `words show`: Show Again forgets a slide the last clear took off that
        // can't come back, and only then refuses; a plan refused before it would keep it.
        // `show-picked`: its refusal comes after Enter is carried out (the slide picked taken).
        // `group NAME|LETTER`: foreseen for Live lock (`show::foresee`), not yet planned.
        // `pick SLIDE` sets the pick, then takes it back when it doesn't
        // hold; `pick next|previous` moves it as it finds where to (`&mut`). `announce SONG|
        // media|media-playlist` and `voxlive show`: whether they refuse is known only once they
        // are tried. `undo` and `redo` take back the window's own changes, through the editors.
        (Area::Show, 13),
        (Area::Songs, 0),
        // `object add … media`: the picture is read and copied into the app's pictures as it is
        // added, and whether it can be, its size (so where it goes) and its copy's name are known
        // only then.
        (Area::Slides, 1),
        // `playlist passage`: a passage is read through the Bible shelf, which loads each
        // Bible as it is first read (`&mut`), so a plan, which takes the app as it is, can't
        // read one yet.
        (Area::Playlists, 1),
        // `audio play`, `audio next` and `audio previous`: whether the track can be played, and
        // whether the sound output answers, are known only once it is tried (`audio_outcome`);
        // `next` with Shuffle on picks at random as it goes. `media show`: a camera or capture
        // input opens as it is shown, and its reply waits on it. `media-playlist play`: a
        // followed folder is read again as it starts (`check_folders`, `&mut`), so what it starts
        // with is known only then. `media add`, `audio add`, `backdrop set`: the files are read
        // as they are added. `media samples`: it writes the sample pictures first. `media copy`: its
        // file is read and copied after the reply, and a followed folder's is refused. `media input
        // add|set`: the inputs are looked for as they are named (`input_typed`, `&mut`).
        (Area::Media, 12),
        (Area::Themes, 0),
        (Area::Screens, 0),
        (Area::Timers, 0),
        // `message set`: a setting refused leaves those before it made, not saved (`text=…
        // leaves=soon`), so a plan refused before any of them would make less than it does.
        (Area::Messages, 1),
        // `prop new NAME PICTURE` and `prop set PROP picture=ITEM`: the picture is copied into the
        // app's pictures as it is read, and whether it is a picture is known only then. (A name
        // of several words typed after `prop new` could end in a picture's file, so it is looked
        // for on the disk, which a plan never does.)
        (Area::Props, 2),
        // `macro run`: its steps are carried out one after another, each from what the one before
        // left (a song it goes to runs its first slide's own actions), so what it does is known
        // only by running it.
        (Area::Macros, 1),
        // `settings set start_at_login=`: its refusal and its answer are the system's, known only
        // by asking it. `agents hold`, `live-lock`, `stop` and `undo`: the person's own safety
        // controls, which must act on the instant and never be refused as a plan gone stale (and
        // `undo` first keeps what was deleted, `&mut`). `notices answer` (all six): the answer
        // is what the notices say after it. `menu`, `front` and `mcp`: answered by the window's
        // own menu, or by `sp` without the app. `mixer mute` … `scene`: the rate a sender may
        // send at is counted as each is looked at (`&mut`), by who sends it. The rows that hold
        // a secret or read the keychain (`voxlive`, `canva` and `timelychurch connect`, the
        // `retry`s, `voxlive` and `canva disconnect`), and those known to go through only once
        // tried (`canva sync`, `import` and `presentation`, `mirror on|off`, `allow` and `deny`,
        // `reports on|off`). `timelychurch use-newer`, `catalog` and `songbook`: made from what
        // is read from disk or fetched. `deck`: its layout is read as it is first wanted.
        (Area::Settings, 51),
        (Area::Stage, 0),
        // `output test`: it sends to where the output sends, and says what came of it.
        (Area::Values, 1),
        // `bible REFERENCE` (`--add` too): the shelf loads each Bible as it is first read
        // (`&mut`). `bible options` with settings: one refused leaves those before it made, as
        // `message set` does. `bible install FILE`: the file is read on a thread of its own, and
        // whether it is a Bible known only then.
        (Area::Bible, 4),
        // The song files: `song import` (all four shapes) and `songs find --import` read and
        // parse the files, packs and presentations, on threads of their own; `song export`
        // writes a pack in the background; `song reload` (both shapes) takes what the file says
        // when it is read, after the library's writer has written what it holds (`&mut`).
        // (`song keep` is on plan and apply.) `songs find --undo`: which songs are as the import
        // wrote them is told from their files, on a thread of its own.
        (Area::Import, 9),
        // `update check` and `update install`: what a check finds, and whether the version ready
        // can go in, are known only once they are tried. `update put-back` and `update go-back`
        // put files back and start the app again: whether the copy or the version before is
        // whole is known only once it is read.
        (Area::Updates, 4),
        // `remote on|off`, `port`, `listen` and `certificate new`, `overlays on|off` and `overlays
        // port`: whether the port opens is known only once it is tried, and `certificate new`
        // makes a key. `overlays logo` and `overlays custom example` read and write files, and
        // `room attach` asks the box at the address it is given: a plan, which looks at no file
        // and asks nothing, can't say whether they would do it, or that anything is there. The
        // four that hand a room over (`room release|take`, `room main disconnect|connect`) open
        // or close its link at once.
        (Area::Remote, 13),
    ];

    /// Which rows are on plan and apply and which aren't yet, area by area (`--nocapture`
    /// prints the table): the list above, and the counts of what isn't, held exactly.
    #[test]
    fn the_rows_on_plan_and_apply_and_those_not_yet() {
        let on: Vec<&str> = CATALOG.iter().filter(|spec| spec.run.is_some()).map(|spec| spec.id).collect();
        assert_eq!(on, ON_PLAN, "the rows on plan and apply");
        for spec in CATALOG.iter().filter(|spec| spec.run.is_some()) {
            assert_ne!(spec.access, Access::Read, "{}: a row that only reads has nothing to plan", spec.id);
        }
        let mut said = Vec::new();
        let mut table = String::from("area      on plan  not yet  reads\n");
        for (area, pinned) in NOT_YET {
            let rows: Vec<_> = CATALOG.iter().filter(|spec| spec.area == *area).collect();
            let planned = rows.iter().filter(|spec| spec.run.is_some()).count();
            let reads = rows.iter().filter(|spec| spec.access == Access::Read).count();
            let not_yet = rows.len() - planned - reads;
            table.push_str(&format!("{:<9} {planned:>7}  {not_yet:>7}  {reads:>5}\n", format!("{area:?}")));
            if not_yet != *pinned {
                said.push(format!("{area:?}: {not_yet} rows not on plan and apply, not {pinned}"));
            }
        }
        eprintln!("{table}");
        for spec in CATALOG {
            assert!(NOT_YET.iter().any(|(area, _)| *area == spec.area), "{:?} is counted", spec.area);
        }
        assert!(said.is_empty(), "{}", said.join("\n"));
    }

    /// `planned` looks no further than the first word when no row on plan and apply begins with
    /// it, and finds just what reading the words whole finds: for every row's examples, typed in
    /// capitals too, and for the words a key sends many times a second.
    #[test]
    fn a_row_on_plan_and_apply_is_known_from_its_first_word_as_from_all_its_words() {
        use crate::commands::resolve::{resolve, tests::received};
        let whole = |sent: &[String]| {
            let (words, _) = crate::control::playlist_order_words(sent);
            resolve(words).filter(|parsed| parsed.spec.run.is_some()).map(|parsed| parsed.spec.id)
        };
        let mut found = std::collections::BTreeSet::new();
        for spec in CATALOG {
            for example in spec.examples {
                let typed = received(spec, example);
                let capitals: Vec<String> = typed.iter().map(|word| word.to_uppercase()).collect();
                for sent in [typed, capitals] {
                    let quick = super::planned(&sent).map(|parsed| parsed.spec.id);
                    assert_eq!(quick, whole(&sent), "{sent:?}");
                    found.extend(quick);
                }
            }
        }
        let on: std::collections::BTreeSet<&str> = ON_PLAN.iter().copied().collect();
        assert_eq!(found, on, "every row on plan and apply has an example");
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<String>>();
        for line in ["output test Hall", "go --aim 2", "playlist go 2", "playlist Sunday --rev 0"] {
            assert!(super::planned(&words(line)).is_none(), "{line}");
        }
        assert!(super::planned(&words("PLAYLIST NEW Easter --rev 0")).is_some(), "the first word in capitals");
        // `prev` and `back` are Previous, as typed; words that are no row's shape go to the
        // handler, which says how its command is used.
        for (line, id) in [("prev", Some("previous")), ("BACK --aim 2", Some("previous.aim")), ("next zzz", None)] {
            assert_eq!(super::planned(&words(line)).map(|parsed| parsed.spec.id), id, "{line}");
        }
    }
}
