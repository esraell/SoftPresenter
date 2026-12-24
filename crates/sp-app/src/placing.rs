//! Where a picture or video asked for goes, once its file is in the library ([`crate::bringing`]).
//!
//! It goes where it was asked for, by that thing's id ([`Onto`]): the operator adds a picture to
//! a slide and clicks the next one, closes the editor or moves the prop, and it still goes in,
//! as one step for Undo. Only when the thing itself is gone is it left out, with a word. Several
//! files are brought one after the other ([`Errand`]), so each goes in as it comes and they lie
//! in the order they were dropped in. Of two pictures chosen for the same thing (a prop, a
//! theme, a box) the last one counts, however long each takes ([`HomeState::picture_choices`]).
//!
//! Until then something shows that it is coming: on the slide in the editor its still, or its
//! name ([`StandIn`]), and in the Props tab its name. Neither is part of anything kept.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

use sp_engine::Show;
use sp_model::{MediaItem, Slide, Uuid};
use sp_render::Picture;

use crate::App;
use crate::editor::{self, EditDraft};
use crate::home::HomeState;
use crate::i18n::tf;
use crate::images::{Brought, Imported};
use crate::put_song::{MediaPut, SlideId};

/// What a picture was asked for, by its id, whatever is open now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Onto {
    /// A song's slide.
    Slide(SlideId),
    /// A prop's own objects.
    Prop(Uuid),
    /// A stage layout.
    Layout(Uuid),
    /// A theme's template, of its usual ones (`set` `None`) or a version's.
    Template { theme: Uuid, set: Option<Uuid>, template: Uuid },
    /// A theme: the picture behind it.
    Theme(Uuid),
    /// A prop: the picture becomes all it shows.
    WholeProp(Uuid),
}

impl Onto {
    /// What the editor has open.
    pub(crate) fn open(show: &Show, state: &HomeState) -> Option<Onto> {
        let draft = state.editing.as_ref()?;
        if let Some(edit) = &state.theme_edit {
            return Some(Onto::Template {
                theme: edit.theme.id,
                set: edit.version,
                template: edit.open_template()?.id,
            });
        }
        match draft.at.presentation {
            crate::props::PROP_SLOT => state.props.get(draft.at.slide).map(|prop| Onto::Prop(prop.id)),
            crate::stage::STAGE_SLOT => state.stage_layouts.get(draft.at.slide).map(|layout| Onto::Layout(layout.id)),
            _ => SlideId::open(show, state).map(Onto::Slide),
        }
    }

    /// Whether what comes for it is to be seen in the editor now.
    fn is_in_view(self, show: &Show, state: &HomeState) -> bool {
        match self {
            Onto::Theme(theme) => state.theme_edit.as_ref().is_some_and(|edit| edit.theme.id == theme),
            _ => Onto::open(show, state) == Some(self),
        }
    }

    /// The thing that takes one picture only, so that the last one chosen for it counts: the box
    /// `into`, a prop or a theme.
    fn takes_one(self, into: Option<Uuid>) -> Option<Uuid> {
        match self {
            Onto::Theme(id) | Onto::WholeProp(id) => Some(id),
            _ => into,
        }
    }
}

/// What a file window for a picture was opened for ([`App::picture_asked_for`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct PictureFor {
    onto: Onto,
    into: Option<Uuid>,
    picked: Option<Uuid>,
}

impl PictureFor {
    pub(crate) fn is_for_a_theme(self) -> bool {
        matches!(self.onto, Onto::Theme(_))
    }

    /// What the log calls its window.
    pub(crate) fn window_name(self) -> &'static str {
        if self.is_for_a_theme() { "Theme Picture" } else { "Slide Picture or Video" }
    }
}

/// Files brought for one thing, one after the other.
struct Errand {
    onto: Onto,
    /// The picture box whose picture it becomes; none: each is added.
    into: Option<Uuid>,
    /// What was picked out in the editor when it was asked for.
    picked: Option<Uuid>,
    files: VecDeque<File>,
}

struct File {
    path: PathBuf,
    /// What it is called where it is spoken of.
    name: String,
    /// Its name in the media bin, for one that may be in the library already.
    bin_name: Option<String>,
    /// The bin's item it is, when it is only to come while that is there.
    item: Option<Uuid>,
    stand_in: Uuid,
}

impl File {
    fn of(path: PathBuf) -> File {
        let name = crate::images::source_file_name(&path).unwrap_or_else(|| path.display().to_string());
        File { path, name, bin_name: None, item: None, stand_in: Uuid::new_v4() }
    }
}

/// A video of the media bin asked for before its still, which gives its shape, has been read.
pub(crate) struct AwaitsStill {
    pub(crate) name: String,
    item: Uuid,
    onto: Onto,
    picked: Option<Uuid>,
    stand_in: Uuid,
    /// Since when it is known to play without a still, while that is read once more.
    plays_since: Option<Instant>,
    /// Until when it is waited for though it can't be played: its copying may only stand still.
    whole_until: Option<Instant>,
    /// Its check was asked for, for this.
    check_asked: bool,
    /// The notice that says that it waits for its check.
    told: Option<String>,
}

impl AwaitsStill {
    /// When what it waits for now is over.
    pub(crate) fn until(&self) -> Option<Instant> {
        self.whole_until.or_else(|| self.still_until())
    }

    /// Until when it waits for its still to be read once more: a file that doesn't answer (its drive
    /// has gone) isn't waited for any longer than a reader waits for one.
    fn still_until(&self) -> Option<Instant> {
        self.plays_since.map(|since| since + crate::video_wait::limit())
    }

    /// Notes whether it plays while its still is read once more. When it doesn't, as with another file
    /// located for it, there is no such end, and a later one counts anew.
    fn reads_once_more(&mut self, so: bool, now: Instant) {
        self.plays_since = so.then(|| self.plays_since.unwrap_or(now));
    }

    /// Whether the wait for its still is over.
    fn is_over(&self, now: Instant) -> bool {
        self.still_until().is_some_and(|until| until <= now)
    }
}

/// What came of putting media somewhere ([`App::put_media`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Put {
    Done,
    /// What it was for isn't there any more.
    Gone,
    /// It would take away what is being edited at the computer now.
    BeingEdited,
}

/// A picture on its way to what the editor shows, by its still or its name. It is drawn by the
/// editor alone, never part of the slide.
pub struct StandIn {
    id: Uuid,
    onto: Onto,
    item: Option<Uuid>,
    name: String,
    still: Option<Picture>,
    texture: Option<egui::TextureHandle>,
}

impl StandIn {
    /// The graphics device its texture was made with is gone: it is made again as it is drawn.
    pub(crate) fn forget_texture(&mut self) {
        self.texture = None;
    }

    /// Draws those on their way to what the editor has open: each still where it will be, and
    /// the first with none by its name. `place` turns a place on the slide into one on the window.
    pub(crate) fn show_all(
        state: &mut HomeState,
        show: &Show,
        ui: &egui::Ui,
        slide: egui::Rect,
        place: impl Fn(sp_model::SlideRect) -> egui::Rect,
    ) {
        if state.standing_in.is_empty() {
            return;
        }
        let mut standing_in = std::mem::take(&mut state.standing_in);
        let mut named = false;
        for one in standing_in.iter_mut().filter(|one| one.onto.is_in_view(show, state)) {
            let frame = one.still.as_ref().and_then(|still| {
                sp_model::Object::image(String::new(), String::new(), still.width(), still.height()).frame
            });
            if let (Some(still), Some(frame)) = (&one.still, frame) {
                let texture = one.texture.get_or_insert_with(|| {
                    let image = crate::backdrop::color_image(still);
                    ui.ctx().load_texture("a picture on its way", image, egui::TextureOptions::LINEAR)
                });
                let place = place(frame);
                egui::Image::from_texture((texture.id(), place.size())).paint_at(ui, place);
            } else if !std::mem::replace(&mut named, true) {
                let font = egui::FontId::proportional(15.0);
                let room = (slide.width() - 48.0).max(40.0);
                let words = ui.painter().layout(coming(&one.name), font, egui::Color32::WHITE, room);
                let plate = egui::Rect::from_center_size(slide.center(), words.size() + egui::vec2(28.0, 18.0));
                ui.painter().rect_filled(plate, 8.0, egui::Color32::from_black_alpha(190));
                ui.painter().galley(plate.center() - words.size() / 2.0, words, egui::Color32::WHITE);
            }
        }
        state.standing_in = standing_in;
    }
}

/// What is shown of a file on its way.
pub(crate) fn coming(name: &str) -> String {
    tf("notices.images.coming", "Adding {name}\u{2026}", &[("name", name)])
}

/// What is said of a file that came when what it was for had gone.
fn not_added(name: &str) -> String {
    tf("notices.images.place_gone", "{name} wasn\u{2019}t added: what it was for is gone.", &[("name", name)])
}

/// What is said of a video that can't go in before it has been checked, while another plays.
fn waits_for_its_check(name: &str) -> String {
    tf(
        "notices.video.in_once_checked",
        "{name} goes in once it has been checked. That can wait until no video plays on the screens.",
        &[("name", name)],
    )
}

/// What is said of a video that was still being copied, it seemed, and never came whole.
fn never_came_whole(name: &str) -> String {
    tf(
        "notices.video.not_whole",
        "{name} wasn\u{2019}t added to the slide: it still can\u{2019}t be played. If it is still being copied, add it again when that is done.",
        &[("name", name)],
    )
}

fn no_longer_in_the_bin(name: &str) -> String {
    tf(
        "notices.images.item_gone",
        "{name} wasn\u{2019}t added to the slide: it is no longer in the media bin.",
        &[("name", name)],
    )
}

/// Puts media on a slide (a prop's, a layout's or a template's): in the box `into`, or added.
/// `media` is called only once there is a place for it.
fn put_on(slide: &mut Slide, into: Option<Uuid>, media: impl FnOnce() -> Vec<Imported>) -> Put {
    match into {
        None => {
            for picture in media() {
                editor::put_picture(slide, &picture);
            }
        }
        Some(id) if editor::is_picture_box(slide, id) => {
            if let Some(picture) = media().first() {
                editor::change_picture(slide, id, picture);
            }
        }
        Some(_) => return Put::Gone,
    }
    Put::Done
}

impl App {
    /// Brings files (dropped in the editor, or chosen in a file window) onto what is open there,
    /// in their order; or the one file into the box `into`.
    pub(crate) fn bring_to_the_editor(&mut self, paths: Vec<PathBuf>, into: Option<Uuid>) {
        let Some((onto, picked)) = self.open_and_picked() else { return };
        self.send_for(Errand { onto, into, picked, files: paths.into_iter().map(File::of).collect() });
    }

    /// What the editor has open, and what is picked out there.
    fn open_and_picked(&self) -> Option<(Onto, Option<Uuid>)> {
        let state = &self.running.as_ref()?.home_state;
        Some((Onto::open(&self.show, state)?, state.editing.as_ref()?.selected))
    }

    /// Adds an item of the media bin to what the editor has open. A video stays where it is, so
    /// it goes in at once, in the shape of its still, or as soon as that has been read. A
    /// picture's copy is made first.
    pub(crate) fn add_bin_item_to_the_editor(&mut self, id: Uuid) {
        let Some(item) = self.show.media().iter().find(|item| item.id == id).cloned() else { return };
        let Some((onto, picked)) = self.open_and_picked() else { return };
        let file = File {
            path: item.path.clone(),
            name: item.name.clone(),
            bin_name: Some(item.name.clone()),
            item: Some(id),
            stand_in: Uuid::new_v4(),
        };
        if !crate::media::is_video(&item.path) {
            self.send_for(Errand { onto, into: None, picked, files: VecDeque::from([file]) });
            return;
        }
        self.show_as_coming(&file, onto);
        self.bin_pictures.hurry(id);
        let (name, stand_in) = (file.name, file.stand_in);
        self.bringing.stills.push(AwaitsStill {
            name,
            item: id,
            onto,
            picked,
            stand_in,
            plays_since: None,
            whole_until: None,
            check_asked: false,
            told: None,
        });
        self.take_stills();
    }

    /// Notes what is to be brought, shows it as coming, and starts on the first file.
    fn send_for(&mut self, errand: Errand) {
        for file in &errand.files {
            self.show_as_coming(file, errand.onto);
        }
        self.bring_next(errand);
    }

    fn show_as_coming(&mut self, file: &File, onto: Onto) {
        let still = file.item.and_then(|item| self.bin_pictures.small(item).cloned());
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        if let Onto::WholeProp(prop) = onto {
            state.prop_pictures.coming.insert(prop, file.name.clone());
        } else {
            let (id, item, name) = (file.stand_in, file.item, file.name.clone());
            state.standing_in.push(StandIn { id, onto, item, name, still, texture: None });
        }
        running.home_window.request_redraw();
    }

    /// Brings the errand's next file, on a thread, and the one after it when that has come.
    fn bring_next(&mut self, mut errand: Errand) {
        let Some(file) = errand.files.pop_front() else { return };
        let mut names = vec![file.name.clone()];
        names.extend(errand.files.iter().map(|file| file.name.clone()));
        let (path, bin_name) = (file.path.clone(), file.bin_name.clone());
        let one = errand.onto.takes_one(errand.into);
        let job = self.bringing.start(
            names,
            move || crate::images::bring(&path, bin_name.as_deref()),
            move |app, job, brought| {
                if app.has_come(&mut errand, &file, job, brought) {
                    app.bring_next(errand);
                }
            },
        );
        if let (Some(one), Some(running)) = (one, self.running.as_mut()) {
            running.home_state.picture_choices.insert(one, job);
        }
    }

    /// Puts a file that has come where it was asked for. False when there is no use in bringing
    /// the rest.
    fn has_come(&mut self, errand: &mut Errand, file: &File, job: u64, brought: Result<Brought, String>) -> bool {
        let Some(running) = self.running.as_mut() else { return false };
        let state = &mut running.home_state;
        running.home_window.request_redraw();
        if let Some(one) = errand.onto.takes_one(errand.into) {
            // Another was chosen since, or it was taken away: that counts.
            if state.picture_choices.get(&one) != Some(&job) {
                state.standing_in.retain(|one| one.id != file.stand_in);
                return false;
            }
            state.picture_choices.remove(&one);
        }
        if let Onto::WholeProp(prop) = errand.onto {
            state.prop_pictures.coming.remove(&prop);
        } else {
            let before = state.standing_in.len();
            state.standing_in.retain(|one| one.id != file.stand_in);
            if state.standing_in.len() == before {
                // Its item left the bin meanwhile, which was said then (`stand_ins_of_gone_item`).
                return true;
            }
        }
        let brought = match brought {
            Ok(brought) => brought,
            Err(problem) => {
                state.notices.trouble(problem);
                return true;
            }
        };
        match self.put_media(errand.onto, errand.into, &mut errand.picked, || vec![brought.keep()]) {
            Put::Done => {
                crate::applog::event("editor", &format!("put {} on the slide", file.name));
                true
            }
            Put::Gone => {
                let rest = errand.files.iter();
                let mut names = vec![file.name.as_str()];
                names.extend(rest.map(|file| file.name.as_str()));
                self.say_trouble(not_added(&names.join(", ")));
                if let Some(running) = self.running.as_mut() {
                    let waits = |one: &StandIn| errand.files.iter().any(|file| file.stand_in == one.id);
                    running.home_state.standing_in.retain(|one| !waits(one));
                }
                false
            }
            Put::BeingEdited => {
                self.say_trouble(tf(
                    "notices.images.being_edited",
                    "{name} wasn\u{2019}t put in: the prop it was for is being edited.",
                    &[("name", &file.name)],
                ));
                false
            }
        }
    }

    /// A video of the media bin for a box of its own, in the shape of its still, or in the shape most
    /// have when it plays though no still of it could be read. `None` until one or the other is known,
    /// and when it can't be shown. A still being read once more (its file was still being copied, say)
    /// isn't given up yet, unless it was `waited` for: a box keeps the shape it goes in with.
    pub(crate) fn video_as_linked(&self, item: &MediaItem, waited: bool) -> Option<Imported> {
        let still = self.bin_pictures.small(item.id);
        let files = &self.running.as_ref()?.home_state.files;
        let without = || {
            files.picture_refused(&item.path)
                && files.refusal(&item.path, &item.name).is_none()
                && (waited || !self.bin_pictures.reading(item.id))
        };
        (still.is_some() || without()).then(|| crate::images::linked_video(item, still))
    }

    /// Puts the videos in whose shape is known by now. False when there was none.
    pub(crate) fn take_stills(&mut self) -> bool {
        let mut took = false;
        let now = Instant::now();
        for mut waits in std::mem::take(&mut self.bringing.stills) {
            // (With its item gone from the bin it has been told of: `stand_ins_of_gone_item`.)
            let Some(item) = self.show.media().iter().find(|item| item.id == waits.item).cloned() else { continue };
            let video = self.video_as_linked(&item, waits.is_over(now));
            let Some(running) = self.running.as_mut() else { continue };
            let state = &mut running.home_state;
            let unchecked = state.files.unchecked(&item.path);
            // Its copying may only have stood still when it was found damaged.
            let whole_until = state.files.may_come_whole_until(&item.path).filter(|until| *until > now);
            let problem = match video {
                // (Its check may still say that it plays without a still.)
                None => match state.media_refusal(&item).filter(|_| !unchecked && whole_until.is_none()) {
                    None => {
                        waits.whole_until = whole_until;
                        let once_more = !unchecked && whole_until.is_none() && state.files.picture_refused(&item.path);
                        if !unchecked && let Some(told) = waits.told.take() {
                            state.notices.withdraw_warning(&told);
                        }
                        waits.reads_once_more(once_more, now);
                        if unchecked {
                            // One of the library's own would wait until the screens are free, all through
                            // a service.
                            let ask = !std::mem::replace(&mut waits.check_asked, true);
                            if ask && self.media_check.placed(&item.path) {
                                let words = waits_for_its_check(&waits.name);
                                state.notices.warning(words.clone());
                                waits.told = Some(words);
                                running.home_window.request_redraw();
                            }
                        } else if once_more {
                            // Before whatever else waits.
                            self.bin_pictures.hurry(item.id);
                        }
                        self.bringing.stills.push(waits);
                        continue;
                    }
                    Some(_) if waits.whole_until.is_some() && state.files.picture_refused(&item.path) => {
                        Some(never_came_whole(&waits.name))
                    }
                    Some(why) => Some(why),
                },
                Some(video) => match self.put_media(waits.onto, None, &mut waits.picked, || vec![video]) {
                    Put::Done => {
                        crate::applog::event("editor", &format!("put {} on the slide", waits.name));
                        None
                    }
                    Put::Gone | Put::BeingEdited => Some(not_added(&waits.name)),
                },
            };
            took = true;
            if let Some(running) = self.running.as_mut() {
                running.home_state.standing_in.retain(|one| one.id != waits.stand_in);
                if let Some(told) = &waits.told {
                    running.home_state.notices.withdraw_warning(told);
                }
                running.home_window.request_redraw();
            }
            if let Some(problem) = problem {
                self.say_trouble(problem);
            }
        }
        took
    }

    /// An item has left the media bin: what was coming of it doesn't.
    pub(crate) fn stand_ins_of_gone_item(&mut self, item: &MediaItem) {
        let stills = std::mem::take(&mut self.bringing.stills);
        let (gone, stay): (Vec<_>, Vec<_>) = stills.into_iter().partition(|waits| waits.item == item.id);
        self.bringing.stills = stay;
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        for told in gone.iter().filter_map(|waits| waits.told.as_ref()) {
            state.notices.withdraw_warning(told);
        }
        let before = state.standing_in.len();
        state.standing_in.retain(|one| one.item != Some(item.id));
        if state.standing_in.len() != before {
            state.notices.trouble(no_longer_in_the_bin(&item.name));
            running.home_window.request_redraw();
        }
    }

    /// What the editors ask a file for now: a theme's picture, a box's, or one to add.
    pub(crate) fn picture_asked_for(&mut self) -> Option<PictureFor> {
        let state = &mut self.running.as_mut()?.home_state;
        if std::mem::take(&mut state.theme_picture_request) {
            let theme = state.theme_edit.as_ref()?.theme.id;
            return Some(PictureFor { onto: Onto::Theme(theme), into: None, picked: None });
        }
        let draft = state.editing.as_ref().map(|draft| draft.serial);
        let into = state.replace_picture_request.take().filter(|(serial, _)| Some(*serial) == draft);
        if !std::mem::take(&mut state.picture_request) && into.is_none() {
            return None;
        }
        let (onto, picked) = self.open_and_picked()?;
        Some(PictureFor { onto, into: into.map(|(_, id)| id), picked })
    }

    /// Brings the file chosen for what was asked.
    pub(crate) fn picture_chosen(&mut self, asked: PictureFor, chosen: Vec<PathBuf>) {
        let Some(path) = chosen.into_iter().next() else { return };
        let PictureFor { onto, into, picked } = asked;
        self.send_for(Errand { onto, into, picked, files: VecDeque::from([File::of(path)]) });
    }

    /// Testing aid: SOFTPRESENTER_PUT_WHEN=<file> does in the editors what the file holds, once it
    /// is there, and takes the file away: a word, and what it is done with, set apart by tabs.
    /// `slide SONG N`, `prop NAME` and `theme NAME` open one, `close` closes it; `drop FILE...`,
    /// `add ITEM` (of the media bin), `choose FILE`, `into FILE` (the first picture box) and
    /// `behind FILE` (the theme) go on what is open, `show PROP ITEM` is the Props tab's Picture,
    /// and `drag ITEM SONG N` drops an item after that slide.
    pub(crate) fn put_by_a_test(&mut self) {
        let Some(asked) = crate::testing_aids::var_os("SOFTPRESENTER_PUT_WHEN") else { return };
        let Some(said) = std::fs::read_to_string(&asked).ok().filter(|said| !said.is_empty()) else { return };
        let mut words = said.split('\t');
        let what = words.next().unwrap_or_default();
        let words: Vec<&str> = words.collect();
        if self.put_as_asked(what, &words).is_none() {
            eprintln!("SOFTPRESENTER_PUT_WHEN: not done: {said}");
        }
        if let Some(running) = self.running.as_ref() {
            running.home_window.request_redraw();
        }
        let _ = std::fs::remove_file(&asked);
    }

    fn put_as_asked(&mut self, what: &str, words: &[&str]) -> Option<()> {
        let word = |at: usize| words.get(at).copied();
        let file = || word(0).map(|path| vec![PathBuf::from(path)]);
        let slide = |show: &Show, song: &str, number: &str| {
            let presentation = show.presentations().iter().position(|have| have.title == song)?;
            Some(sp_engine::SlideRef { presentation, slide: number.parse::<usize>().ok()?.checked_sub(1)? })
        };
        let item = |show: &Show, name: &str| show.media().iter().position(|item| item.name == name);
        let state = &mut self.running.as_mut()?.home_state;
        match what {
            "slide" => state.editing = Some(EditDraft::of(&self.show, slide(&self.show, word(0)?, word(1)?)?)?),
            "prop" => {
                let at = state.props.iter().position(|prop| Some(prop.name.as_str()) == word(0))?;
                state.editing = Some(crate::studio::prop_draft(state, at)?);
            }
            "theme" => {
                let at = self.themes.iter().position(|theme| Some(theme.name.as_str()) == word(0))?;
                state.theme_request = Some(crate::home::ThemeRequest::Edit(at));
                self.handle_themes();
            }
            "close" => match state.theme_edit.as_mut() {
                Some(edit) => edit.leave = true,
                None => state.editing = None,
            },
            "drop" => words.iter().for_each(|path| self.file_dropped(PathBuf::from(path))),
            "add" => {
                state.bin_picture_request = Some(self.show.media()[item(&self.show, word(0)?)?].id);
                self.handle_picture_request();
            }
            "choose" => {
                state.picture_request = true;
                let asked = self.picture_asked_for()?;
                self.picture_chosen(asked, file()?);
            }
            "into" => {
                let draft = state.editing.as_ref()?;
                let slide = &draft.slide;
                let id = slide.objects.iter().map(|object| object.id).find(|id| editor::is_picture_box(slide, *id))?;
                state.replace_picture_request = Some((draft.serial, id));
                let asked = self.picture_asked_for()?;
                self.picture_chosen(asked, file()?);
            }
            "behind" => {
                state.theme_picture_request = true;
                let asked = self.picture_asked_for()?;
                self.picture_chosen(asked, file()?);
            }
            "show" => {
                let prop = state.props.iter().find(|prop| Some(prop.name.as_str()) == word(0))?.id;
                state.prop_pictures.chosen = Some((prop, self.show.media()[item(&self.show, word(1)?)?].id));
                self.handle_prop_pictures();
            }
            "drag" => {
                let items = vec![item(&self.show, word(0)?)?];
                let at = slide(&self.show, word(1)?, word(2)?)?;
                state.slide_request = Some((at, crate::home::SlideRequest::InsertMedia { items, after: true }));
                self.handle_slide_request();
            }
            _ => return None,
        }
        Some(())
    }

    /// Carries out what the Props tab asked of its pictures: one chosen from the media bin becomes
    /// all its prop shows, once it is in the library (a step for Undo); and which of several
    /// pictures of one name a prop shows is found by their contents.
    pub(crate) fn handle_prop_pictures(&mut self) {
        let Some(running) = self.running.as_mut() else { return };
        let asked = &mut running.home_state.prop_pictures;
        let chosen = asked.chosen.take();
        if let Some((stored, among)) = asked.to_tell.take() {
            let compared = stored.clone();
            let work = move || {
                Ok(among.into_iter().find(|(_, path)| crate::pack::same_contents(&compared, path)).map(|(id, _)| id))
            };
            self.bringing.start(Vec::new(), work, move |app, _, found| {
                if let Some(running) = app.running.as_mut() {
                    running.home_state.prop_pictures.told = Some((stored, found.unwrap_or_default()));
                    running.home_window.request_redraw();
                }
            });
        }
        let Some((prop, item)) = chosen else { return };
        let Some(item) = self.show.media().iter().find(|have| have.id == item) else { return };
        let file = File { name: item.name.clone(), ..File::of(item.path.clone()) };
        let onto = Onto::WholeProp(prop);
        self.send_for(Errand { onto, into: None, picked: None, files: VecDeque::from([file]) });
    }

    /// Puts pictures or videos where they were asked for, whatever is open now: one step for Undo.
    /// Open in the editor, it goes on being typed in and dragged on as it was; a new picture is
    /// picked there only if nothing was since it was asked for (`picked`). `media` is called only
    /// once there is a place for it, so a copy nobody takes deletes itself.
    fn put_media(
        &mut self,
        onto: Onto,
        into: Option<Uuid>,
        picked: &mut Option<Uuid>,
        media: impl FnOnce() -> Vec<Imported>,
    ) -> Put {
        // What the editors changed and isn't kept yet goes in first.
        self.take_pending_edit();
        self.take_theme_edit();
        let Some(running) = self.running.as_ref() else { return Put::Gone };
        let open = Onto::open(&self.show, &running.home_state) == Some(onto);
        let ids = |draft: &EditDraft| draft.slide.objects.iter().map(|object| object.id).collect::<Vec<_>>();
        let before = running.home_state.editing.as_ref().filter(|_| open).map(ids);
        let put = match onto {
            Onto::Slide(slide) => match self.put_media_on_slide(slide, into, media) {
                MediaPut::Done(_) => Put::Done,
                MediaPut::SlideGone | MediaPut::BoxGone => Put::Gone,
            },
            Onto::Template { theme, set, template } if !open => {
                self.put_media_on_template(theme, set, template, into, media)
            }
            Onto::Theme(theme) => self.put_picture_behind(theme, media),
            _ => {
                let Some(running) = self.running.as_mut() else { return Put::Gone };
                put_media_in(&mut running.home_state, onto, open, into, media)
            }
        };
        if let (Put::Done, None, Some(before)) = (put, into, before)
            && let Some(running) = self.running.as_mut()
        {
            pick_what_came(&mut running.home_state, &before, picked);
        }
        put
    }

    /// On a template the editor hasn't open.
    fn put_media_on_template(
        &mut self,
        theme: Uuid,
        set: Option<Uuid>,
        template: Uuid,
        into: Option<Uuid>,
        media: impl FnOnce() -> Vec<Imported>,
    ) -> Put {
        let found = self.themes.iter().position(|have| have.id == theme).and_then(|index| {
            let at = self.themes[index].set(set).iter().position(|have| have.id == template)?;
            Some((index, at))
        });
        let Some((index, at)) = found else { return Put::Gone };
        let was = self.themes[index].set(set)[at].clone();
        let mut draft = EditDraft::of_template(&was, at);
        let before = draft.slide.clone();
        let put = put_on(&mut draft.slide, into, media);
        if put != Put::Done || draft.slide == before {
            return put;
        }
        let now = editor::template_from_draft(&was, &before, &mut draft);
        if let Some(place) = self.themes[index].set_mut(set).and_then(|templates| templates.get_mut(at)) {
            *place = now.clone();
        }
        let step = crate::commands::object_rows::template_step(theme, set, was, now);
        self.with_state(|state| state.removed.push(step));
        self.versions_saved(&[index], None);
        Put::Done
    }

    /// Behind a theme: in the Theme Editor, as chosen there, else in the theme as it is kept (whose
    /// picture has no step of its own for Undo once its editor is closed).
    fn put_picture_behind(&mut self, theme: Uuid, media: impl FnOnce() -> Vec<Imported>) -> Put {
        let Some(running) = self.running.as_mut() else { return Put::Gone };
        let state = &mut running.home_state;
        if state.theme_edit.as_ref().is_some_and(|edit| edit.theme.id == theme) {
            state.set_theme_picture(media().pop());
            return Put::Done;
        }
        let Some(index) = self.themes.iter().position(|have| have.id == theme) else { return Put::Gone };
        if let Some(picture) = media().pop() {
            self.themes[index].background_picture = Some(picture.file);
            self.themes[index].background_picture_name = picture.file_name;
            self.versions_saved(&[index], None);
        }
        Put::Done
    }

    /// Slides of media items dragged from the bin into a song, beside the slide at `at`: all of
    /// them at once, as one step for Undo, when the pictures among them are in the library.
    pub(crate) fn bring_dropped_slides(&mut self, items: Vec<MediaItem>, at: sp_engine::SlideRef, after: bool) {
        let Some(song) = self.show.presentations().get(at.presentation) else { return };
        let Some((_, slide)) = song.slide(at.slide) else { return };
        let beside = SlideId { song: song.id, slide: slide.id };
        let names: Vec<String> = items.iter().map(|item| item.name.clone()).collect();
        let all = names.join(", ");
        let work = move || {
            Ok(items
                .into_iter()
                .map(|item| {
                    let brought = (!crate::images::stays_linked(&item))
                        .then(|| crate::images::bring(&item.path, Some(&item.name)));
                    (item, brought)
                })
                .collect::<Vec<_>>())
        };
        self.bringing.start(names, work, move |app, _, brought| {
            let brought = match brought {
                Ok(brought) => brought,
                Err(problem) => return app.say_trouble(problem),
            };
            // The slide dropped beside, wherever it is now.
            let state = app.running.as_ref().map(|running| &running.home_state);
            let Some(at) = beside.place(&app.show, state) else {
                return app.say_trouble(not_added(&all));
            };
            let (slides, problems) = crate::images::dropped_media_slides(brought);
            for problem in problems {
                app.say_trouble(problem);
            }
            app.insert_media_slides(at, slides, after);
        });
    }
}

/// Whether a box of this prop is being typed in or dragged: taken from under the hand, the next
/// key would be the editor's own, or Clear All's.
pub(crate) fn prop_being_edited(state: &HomeState, at: usize) -> bool {
    let Some(prop) = state.props.get(at) else { return false };
    Some(prop.id) == open_prop(state) && state.keeps_open_box(&Slide::new(Vec::new()), &prop.name).is_err()
}

/// [`App::put_media`] for what the window keeps itself: props, stage layouts, and a template open
/// in the Theme Editor.
pub(crate) fn put_media_in(
    state: &mut HomeState,
    onto: Onto,
    open: bool,
    into: Option<Uuid>,
    media: impl FnOnce() -> Vec<Imported>,
) -> Put {
    if open {
        // As a change made in the editor.
        return state.change_draft(|slide| put_on(slide, into, media)).unwrap_or(Put::Gone);
    }
    match onto {
        Onto::Prop(id) => {
            let Some(at) = state.props.iter().position(|prop| prop.id == id) else { return Put::Gone };
            let mut slide = state.props[at].slide.clone();
            let put = put_on(&mut slide, into, media);
            if put == Put::Done {
                crate::commands::object_rows::put_prop(state, at, slide);
            }
            put
        }
        Onto::Layout(id) => {
            let Some(at) = state.stage_layouts.iter().position(|layout| layout.id == id) else { return Put::Gone };
            let layout = &state.stage_layouts[at];
            let mut slide = crate::stage::as_slide(layout);
            let put = put_on(&mut slide, into, media);
            if put == Put::Done {
                let now = crate::stage::with_slide(layout, &slide);
                crate::commands::object_rows::put_stage(state, at, now);
            }
            put
        }
        Onto::WholeProp(id) => {
            let Some(at) = state.props.iter().position(|prop| prop.id == id) else { return Put::Gone };
            if prop_being_edited(state, at) {
                return Put::BeingEdited;
            }
            let Some(picture) = media().pop() else { return Put::Done };
            put_picture_as_prop(state, at, &picture);
            Put::Done
        }
        // A song's slide, a theme and a template that isn't open are the app's to put.
        Onto::Slide(_) | Onto::Theme(_) | Onto::Template { .. } => Put::Gone,
    }
}

fn open_prop(state: &HomeState) -> Option<Uuid> {
    let draft = state.editing.as_ref().filter(|draft| draft.at.presentation == crate::props::PROP_SLOT)?;
    state.props.get(draft.at.slide).map(|prop| prop.id)
}

/// Makes a picture all that the prop at `at` shows: a step for Undo, and an editor open on the
/// prop shows it as it now is.
fn put_picture_as_prop(state: &mut HomeState, at: usize, picture: &Imported) {
    let now = Slide::new(vec![picture.object()]);
    let Some(was) = state.redesign_prop(at, now.clone(), false) else { return };
    let (prop, name) = (state.props[at].id, state.props[at].name.clone());
    let (was, now) = (Box::new(was), Box::new(now));
    state.removed.push(crate::removed::Removed::PropDesign { prop, name, was, now });
}

/// Picks what has just come in the editor, unless something else was picked, typed in or dragged
/// there since it was asked for. `before` are the objects that were there.
fn pick_what_came(state: &mut HomeState, before: &[Uuid], picked: &mut Option<Uuid>) {
    let Some(draft) = state.editing.as_mut() else { return };
    let busy = draft.typing.is_some() || draft.drag.is_some() || draft.renaming.is_some() || !draft.also.is_empty();
    if busy || draft.selected != *picked {
        return;
    }
    let came = draft.slide.objects.iter().rev().map(|object| object.id).find(|id| !before.contains(id));
    if came.is_some() {
        draft.select_only(came);
        state.picking = crate::home::Picking::Nothing;
        *picked = came;
    }
}

/// What the Props tab asks about its pictures, and what it was told ([`App::handle_prop_pictures`]).
#[derive(Default)]
pub struct PropPictures {
    /// A prop, and the media item chosen for it.
    pub chosen: Option<(Uuid, Uuid)>,
    /// The props with a picture on its way, and what that is called.
    pub coming: HashMap<Uuid, String>,
    /// A prop's picture file, and the media items of its name: which is it a copy of?
    pub to_tell: Option<(PathBuf, Vec<(Uuid, PathBuf)>)>,
    /// The last answer.
    pub told: Option<(PathBuf, Option<Uuid>)>,
}

/// Says what was still being copied when the app last quit, and so never went in.
pub(crate) fn say_what_quitting_lost(state: &mut HomeState) {
    let lost = std::mem::take(&mut state.pictures_lost);
    if !lost.is_empty() {
        state.notices.warning(tf(
            "notices.images.quit_before",
            "SoftPresenter closed before this had been copied, so it wasn\u{2019}t added: {names}",
            &[("names", &lost.join(", "))],
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn picture(name: &str) -> Imported {
        Imported {
            file: format!("{name}.png"),
            name: name.to_owned(),
            file_name: Some(format!("{name}.png")),
            width: 160,
            height: 90,
        }
    }

    fn with_props(names: &[&str]) -> HomeState {
        HomeState {
            props: names.iter().map(|name| crate::props::Prop::new((*name).to_owned())).collect(),
            ..HomeState::default()
        }
    }

    fn pictures(slide: &Slide) -> Vec<&str> {
        slide
            .objects
            .iter()
            .filter(|object| editor::is_picture_box(slide, object.id))
            .map(|o| o.name.as_str())
            .collect()
    }

    /// Asked for on one prop, it goes there with another open, and in the editor's own copy when
    /// that one is open.
    #[test]
    fn a_picture_goes_to_the_prop_it_was_asked_for() {
        let show = Show::new(vec![Arc::new(sp_model::parse_song_text("Song", "One\n"))]);
        let mut state = with_props(&["First", "Second"]);
        state.editing = crate::studio::prop_draft(&state, 0);
        let onto = Onto::open(&show, &state).unwrap();
        assert_eq!(onto, Onto::Prop(state.props[0].id));
        state.editing = crate::studio::prop_draft(&state, 1);
        assert_ne!(Onto::open(&show, &state), Some(onto));
        assert_eq!(put_media_in(&mut state, onto, false, None, || vec![picture("Red")]), Put::Done);
        assert_eq!(pictures(&state.props[0].slide), ["Red"]);
        assert!(pictures(&state.props[1].slide).is_empty() && state.removed.len() == 1);
        // Open again: on the draft and the prop together, a step of the editor's own.
        state.editing = crate::studio::prop_draft(&state, 0);
        assert_eq!(put_media_in(&mut state, onto, true, None, || vec![picture("Blue")]), Put::Done);
        assert_eq!(pictures(&state.props[0].slide), ["Red", "Blue"]);
        assert_eq!(state.editing.as_ref().unwrap().slide, state.props[0].slide);
        assert_eq!((state.edit_steps.len(), state.removed.len()), (1, 1));
        // The prop deleted: nobody asks for the copy.
        state.props.remove(0);
        assert_eq!(put_media_in(&mut state, onto, false, None, || unreachable!()), Put::Gone);
    }

    /// The prop opened while its picture was copied: the editor shows it too, so its next change
    /// doesn't write the old design back. Not while something of it is picked.
    #[test]
    fn a_prop_opened_meanwhile_keeps_its_new_picture() {
        let mut state = with_props(&["Logo"]);
        let onto = Onto::WholeProp(state.props[0].id);
        state.props[0].slide = Slide::new(vec![sp_model::Object::shape(sp_model::Shape::Ellipse)]);
        state.editing = crate::studio::prop_draft(&state, 0);
        let shape = state.props[0].slide.objects[0].id;
        state.editing.as_mut().unwrap().select_only(Some(shape));
        assert_eq!(put_media_in(&mut state, onto, false, None, || unreachable!()), Put::BeingEdited);
        state.editing.as_mut().unwrap().select_only(None);
        assert_eq!(put_media_in(&mut state, onto, false, None, || vec![picture("Red")]), Put::Done);
        assert_eq!(pictures(&state.editing.as_ref().unwrap().slide), ["Red"]);
        assert_eq!(state.editing.as_ref().unwrap().slide, state.props[0].slide);
    }

    /// What came is picked, as Add picks it; not when another box was picked meanwhile.
    #[test]
    fn what_came_is_picked_only_if_nothing_else_was() {
        let mut state = with_props(&["Logo"]);
        state.editing = crate::studio::prop_draft(&state, 0);
        let onto = Onto::Prop(state.props[0].id);
        let mut picked = None;
        let mut add = |state: &mut HomeState, name: &str| {
            let before: Vec<Uuid> =
                state.editing.as_ref().unwrap().slide.objects.iter().map(|object| object.id).collect();
            put_media_in(state, onto, true, None, || vec![picture(name)]);
            pick_what_came(state, &before, &mut picked);
            let draft = state.editing.as_ref().unwrap();
            draft.slide.objects.iter().find(|object| Some(object.id) == draft.selected).map(|o| o.name.clone())
        };
        assert_eq!(add(&mut state, "Red").as_deref(), Some("Red"));
        assert_eq!(add(&mut state, "Blue").as_deref(), Some("Blue"), "the second of a drop too");
        let red = state.props[0].slide.objects[0].id;
        state.editing.as_mut().unwrap().select_only(Some(red));
        assert_eq!(add(&mut state, "Green").as_deref(), Some("Red"));
    }

    /// A video known to play waits for its still to be read once more, but not for ever: its file may
    /// never answer.
    #[test]
    fn a_still_read_once_more_is_waited_for_only_so_long() {
        let now = Instant::now();
        let mut waits = AwaitsStill {
            name: "Waves.mp4".to_owned(),
            item: Uuid::new_v4(),
            onto: Onto::Prop(Uuid::new_v4()),
            picked: None,
            stand_in: Uuid::new_v4(),
            plays_since: None,
            whole_until: None,
            check_asked: false,
            told: None,
        };
        assert!(waits.until().is_none() && !waits.is_over(now), "not known to play: its first still");
        waits.reads_once_more(true, now);
        let until = waits.until().expect("an end");
        assert!(until > now && !waits.is_over(now));
        waits.reads_once_more(true, until);
        assert!(waits.is_over(until), "the end stays where it was");
        // Another file was located for it: one that is over but can't go in would wake the window for ever.
        waits.reads_once_more(false, until);
        assert!(waits.until().is_none() && !waits.is_over(until));
        // Nor does the end of the wait for the rest of its file put it in without its shape.
        waits.whole_until = Some(now);
        assert!(waits.until() == Some(now) && !waits.is_over(until));
    }

    #[test]
    fn what_quitting_lost_is_said_once_at_the_next_start() {
        let state = HomeState { pictures_lost: vec!["Red.png".to_owned()], ..HomeState::default() };
        let prefs = state.prefs();
        let mut next = HomeState::default();
        next.apply_prefs(&prefs);
        say_what_quitting_lost(&mut next);
        assert!(next.notices.newest().is_some_and(|said| said.contains("Red.png")));
        assert!(next.prefs().pictures_lost.is_empty());
    }
}
