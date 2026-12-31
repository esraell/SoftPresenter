//! The Backdrop: one picture that stands where the audience screens would be black.
//!
//! It is under every layer (the screen's colour, then the Backdrop, then media, the slide,
//! props and messages), on the screens `screens::shows_backdrop` names, and it is no layer:
//! nothing that is put on screen or cleared touches it, no lamp lights for it, and "nothing on
//! screen" stays true with only it up. It is set from a picture's menu in the media bin, from
//! Settings › Screens, or with `sp backdrop set`, and taken away there too.
//!
//! **Its own copy.** The picture is copied into the `Backdrop` folder of the app's data folder
//! when it is set, under a name of its own (`<the backdrop's id>.<the file's ending>`), so the
//! bin's picture can be deleted and the original moved without the screens going black. A copy
//! no longer in use is kept until the app next starts or quits (Undo can bring the backdrop
//! before back meanwhile), when [`sweep`] deletes every file in the folder but the one in use.
//!
//! **Kept, or not.** With Always Stays Up on (the start) it is there at every start until it is
//! removed; switched off, it goes when the app quits ([`Backdrop::at_next_start`]).
//!
//! **Still means still.** The picture is read once, off the window's thread ([`Reader`]), and
//! handed to the screens' thread read (`output::OutputMsg::Backdrop`); drawing it asks for no
//! redraw of its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use sp_model::{ImageFit, Uuid};
use sp_render::Picture;

use crate::i18n::{t, tf};
use crate::media::{SHORT_LOOK_EVERY, Unread};
use crate::picture_reading::Wanted;

/// The folder's name in the app's data folder.
const FOLDER: &str = "Backdrop";

/// How large the copy drawn in the operator's window is at most, on its longer side.
const SMALL_SIDE: u32 = 640;

fn fill() -> ImageFit {
    ImageFit::Fill
}

fn kept() -> bool {
    true
}

/// The Backdrop as it is kept in the settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backdrop {
    /// Its own id, new each time a picture is set: it names the copy and its thumbnails.
    pub id: Uuid,
    /// The copy's name in the Backdrop folder.
    pub file: String,
    /// The picture's name as it was set (a file's name, or the bin's name for it).
    pub name: String,
    /// The media bin's item it was set from, for that tile's tag and its menu's tick; none for
    /// a file from this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<Uuid>,
    /// Fill the screen (the start) or Fit inside it.
    #[serde(default = "fill")]
    pub fit: ImageFit,
    /// Always Stays Up: on (the start), it is there at every start; off, it goes at quit.
    #[serde(default = "kept")]
    pub keep: bool,
}

impl Backdrop {
    /// The picture's name without its ending, as the readout, the card and `sp status` say it.
    pub fn bare_name(&self) -> String {
        bare_name(&self.name)
    }

    /// Where its copy is.
    pub fn path(&self) -> Option<PathBuf> {
        Some(folder()?.join(safe_name(&self.file)?))
    }

    /// How the screens fit it: Fill, unless it is set to Fit.
    pub fn drawn_fit(&self) -> ImageFit {
        if self.fit == ImageFit::Fit { ImageFit::Fit } else { ImageFit::Fill }
    }

    /// True when this is the backdrop set from that item of the media bin.
    pub fn is_item(&self, item: Uuid) -> bool {
        self.item == Some(item)
    }
}

/// What is kept of the backdrop for the next start: all of it with Always Stays Up on, and
/// nothing with it off. Asked as the app quits, and again as it starts (so a copy that crashed,
/// or was ended by the system, forgets it all the same).
pub fn at_next_start(backdrop: Option<Backdrop>) -> Option<Backdrop> {
    backdrop.filter(|backdrop| backdrop.keep)
}

/// A name without its ending: "Ember.jpg" is "Ember".
pub fn bare_name(name: &str) -> String {
    match Path::new(name).file_stem() {
        Some(stem) if !stem.is_empty() => stem.to_string_lossy().into_owned(),
        _ => name.to_owned(),
    }
}

/// The Backdrop folder in the app's data folder.
pub fn folder() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join(FOLDER))
}

/// A copy's name, if it is one plain file name (a settings file edited by hand can't point the
/// app outside its folder).
fn safe_name(file: &str) -> Option<&str> {
    let mut parts = Path::new(file).components();
    matches!((parts.next(), parts.next()), (Some(std::path::Component::Normal(_)), None)).then_some(file)
}

/// True for a file a backdrop can be made from: a picture, by its name's ending. Never a video.
pub fn is_picture(path: &Path) -> bool {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    crate::media::PICTURES.contains(&ending.as_str())
}

/// Makes a backdrop of a picture file: copies it into `folder` under a name of its own and
/// gives what to keep. `name` is what the picture is called (the bin's name for it, or the
/// file's), `item` the bin's item it is, and `was` the backdrop until now, whose Size and Always
/// Stays Up the new one keeps. The error is a plain sentence for the operator; nothing is left
/// in the folder then.
pub fn make_in(
    folder: &Path,
    source: &Path,
    name: &str,
    item: Option<Uuid>,
    was: Option<&Backdrop>,
) -> Result<Backdrop, String> {
    let shown = if name.trim().is_empty() {
        source.file_name().map_or_else(|| source.display().to_string(), |n| n.to_string_lossy().into_owned())
    } else {
        name.to_owned()
    };
    if !is_picture(source) {
        return Err(tf(
            "notices.backdrop.not_picture",
            "{name} is not a picture, so it can\u{2019}t be the backdrop. The backdrop is a picture: PNG, JPEG, HEIC, TIFF and the like.",
            &[("name", &shown)],
        ));
    }
    let not_kept = |e: std::io::Error| {
        tf(
            "notices.backdrop.not_copied",
            "Could not keep a copy of {name} for the backdrop: {error}",
            &[("name", &shown), ("error", &e.to_string())],
        )
    };
    // A file that isn't a picture under its name is refused before it is copied, not found out by
    // black screens; and by its own name, not the copy's. (One that isn't there is said to be gone.)
    std::fs::metadata(source).map_err(not_kept)?;
    crate::images::measure(source)?;
    std::fs::create_dir_all(folder).map_err(not_kept)?;
    let id = Uuid::new_v4();
    let ending = source.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let file = format!("{id}.{ending}");
    // Copied under another name and then renamed, so a quit part way never leaves a copy that
    // is there but cut short.
    crate::bringing::window_reads("a picture copied for the backdrop");
    let writing = folder.join(format!("{file}.tmp"));
    let copied = std::fs::copy(source, &writing).and_then(|_| std::fs::rename(&writing, folder.join(&file)));
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&writing);
        return Err(not_kept(e));
    }
    Ok(Backdrop {
        id,
        file,
        name: shown,
        item,
        fit: was.map_or(ImageFit::Fill, Backdrop::drawn_fit),
        keep: was.is_none_or(|was| was.keep),
    })
}

/// Deletes every file in `folder` but those named in `keep` (the backdrop in use, if any): the
/// copies of backdrops since changed or removed, and a copy cut short. Run as the app starts
/// and as it quits. Gives how many it deleted; a folder that isn't there is nothing to do.
pub fn sweep_in(folder: &Path, keep: &[&str]) -> usize {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    let mut gone = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let kept = name.to_str().is_some_and(|name| keep.contains(&name));
        if !kept && entry.file_type().is_ok_and(|kind| kind.is_file()) && std::fs::remove_file(entry.path()).is_ok() {
            gone += 1;
        }
    }
    gone
}

/// [`sweep_in`] on the app's own Backdrop folder, said in the log when anything went.
pub fn sweep(in_use: Option<&Backdrop>) {
    let Some(folder) = folder() else { return };
    let keep: Vec<&str> = in_use.map(|backdrop| backdrop.file.as_str()).into_iter().collect();
    let gone = sweep_in(&folder, &keep);
    if gone > 0 {
        crate::applog::event("backdrop", &format!("deleted {gone} copies of pictures no longer the backdrop"));
    }
}

/// A backdrop's picture as read: for the screens, and a small copy for the operator's window.
#[derive(Clone)]
pub struct Read {
    pub full: Picture,
    pub small: Picture,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// Reads the backdrop's picture, off the window's thread: a big photo takes a good part of a
/// second to decode. One reading at a time is waited for; a backdrop changed meanwhile lets go
/// of the one before by its id.
pub struct Reader {
    done_tx: Sender<(Uuid, Result<Read, Unread>)>,
    done_rx: Receiver<(Uuid, Result<Read, Unread>)>,
    wake: Wake,
    /// The backdrop being read, by its id; another set, or none, gives its reading up.
    reading: Option<(Uuid, Wanted)>,
    /// The backdrop read, or that couldn't be (its copy is gone, or isn't a picture).
    read: Option<(Uuid, Option<Read>)>,
    /// When to read it again: this computer hadn't the memory for it just then.
    again: Option<Instant>,
}

impl Reader {
    /// `wake` is called on the reader's thread each time a reading is done.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Reader {
        let (done_tx, done_rx) = channel();
        Reader { done_tx, done_rx, wake: Arc::new(wake), reading: None, read: None, again: None }
    }

    /// Says which backdrop is set now (or none), with where its copy is: one not read yet is
    /// read, and what was read of another is let go.
    pub fn want(&mut self, backdrop: Option<(Uuid, Option<PathBuf>)>) {
        if let Some((_, wanted)) =
            self.reading.take_if(|(reading, _)| backdrop.as_ref().is_none_or(|(id, _)| id != reading))
        {
            wanted.let_go();
        }
        let Some((id, path)) = backdrop else {
            (self.reading, self.read, self.again) = (None, None, None);
            return;
        };
        let again = self.again.is_some_and(|at| at <= Instant::now());
        if self.reading.is_some() || !again && self.read.as_ref().is_some_and(|(have, _)| *have == id) {
            return;
        }
        // (Tried again, its card goes on saying it is missing until it has been read.)
        if self.read.as_ref().is_some_and(|(have, _)| *have != id) {
            self.read = None;
        }
        self.again = None;
        let wanted = Wanted::default();
        self.reading = Some((id, wanted.clone()));
        let (tx, wake) = (self.done_tx.clone(), self.wake.clone());
        let work = move || {
            let read = match &path {
                Some(path) => crate::media::read_for_screens(path, &wanted),
                None => Err("no place to keep it on this computer".to_owned().into()),
            };
            // Given up: nobody is told. Undo brings a backdrop back with the id it had, so its next
            // reading would take this for its own answer.
            if !wanted.still() {
                return;
            }
            let read = read.map(|full| Read { small: full.shrunk(SMALL_SIDE), full });
            if tx.send((id, read)).is_ok() {
                wake();
            }
        };
        if let Err(e) = std::thread::Builder::new().name("backdrop".to_owned()).spawn(work) {
            crate::applog::event("backdrop", &format!("could not start reading the backdrop's picture: {e}"));
            (self.reading, self.read) = (None, Some((id, None)));
        }
    }

    /// Takes in what the reader has read. True when the backdrop set now was read, or couldn't
    /// be (said in the log, once: it is not read again until another is set, unless this computer
    /// only hadn't the memory for it then).
    pub fn take(&mut self) -> bool {
        let mut changed = false;
        while let Ok((id, read)) = self.done_rx.try_recv() {
            if self.reading.as_ref().is_none_or(|(reading, _)| *reading != id) {
                continue;
            }
            self.reading = None;
            if let Err(why) = &read {
                self.again = why.passing.then(|| Instant::now() + SHORT_LOOK_EVERY);
                // (Said once, not at each try.)
                if self.read.is_none() {
                    crate::applog::event(
                        "backdrop",
                        &format!(
                            "The backdrop's picture is missing or can't be read, so the screens are black: {}",
                            why.said
                        ),
                    );
                }
            }
            self.read = Some((id, read.ok()));
            changed = true;
        }
        changed
    }

    /// When it is to be read again, if this computer hadn't the memory for it.
    pub fn again(&self) -> Option<Instant> {
        self.again
    }

    /// The backdrop's picture, once it is read.
    pub fn read(&self, id: Uuid) -> Option<&Read> {
        self.read.as_ref().filter(|(have, _)| *have == id).and_then(|(_, read)| read.as_ref())
    }

    /// True when the backdrop's copy is gone or couldn't be read: the screens are black, and
    /// its card says so.
    pub fn missing(&self, id: Uuid) -> bool {
        self.read.as_ref().is_some_and(|(have, read)| *have == id && read.is_none())
    }
}

/// What the window asks of the backdrop, carried out by the app (`handle_backdrop_request`).
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Use this item of the media bin (by its id).
    Item(Uuid),
    /// Use this picture file, without putting it in the bin.
    File(PathBuf),
    /// Open the computer's file window for a picture.
    AskFile,
    /// Take it away: the screens are black again when nothing is showing.
    Remove,
}

/// The backdrop's small picture as a picture the window can draw (for its card in Settings),
/// and its size: made of the small copy the first time it is asked for, and again when the
/// backdrop is another. None with no backdrop, or while its picture is being read or missing.
pub fn texture(ctx: &egui::Context, state: &mut crate::home::HomeState) -> Option<(egui::TextureId, egui::Vec2)> {
    let Some(id) = state.backdrop.as_ref().map(|backdrop| backdrop.id) else {
        state.backdrop_texture = None;
        return None;
    };
    if state.backdrop_texture.as_ref().is_none_or(|(of, _)| *of != id) {
        state.backdrop_texture = None;
        let (_, small) = state.backdrop_small.as_ref().filter(|(of, _)| *of == id)?;
        let image = color_image(small);
        state.backdrop_texture = Some((id, ctx.load_texture("backdrop", image, egui::TextureOptions::LINEAR)));
    }
    let (_, texture) = state.backdrop_texture.as_ref()?;
    Some((texture.id(), texture.resolution_vec2()))
}

/// A picture as one the window can draw.
pub(crate) fn color_image(picture: &Picture) -> egui::ColorImage {
    let size = [picture.width() as usize, picture.height() as usize];
    // The reader's pixels have straight alpha, with red or blue first.
    let mut pixels = picture.pixels().to_vec();
    if picture.blue_first() {
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied(size, &pixels)
}

/// The part of a picture `size` across that fills a place of `place`'s shape, cut evenly at
/// the two sides that hang over: as the texture's own coordinates, 0 to 1.
pub fn covering(size: egui::Vec2, place: egui::Vec2) -> egui::Rect {
    let (have, want) = (size.x / size.y.max(1.0), place.x / place.y.max(1.0));
    let (across, down) = if have > want { (want / have, 1.0) } else { (1.0, have / want) };
    egui::Rect::from_center_size(egui::pos2(0.5, 0.5), egui::vec2(across, down))
}

/// True for an item of the media bin a backdrop can be made from: a picture, never a video or
/// a video input.
pub fn item_is_picture(item: &sp_model::MediaItem) -> bool {
    item.ndi.is_none() && is_picture(&item.path)
}

/// What the window and `sp` say once a picture is the backdrop.
fn set_words(name: &str) -> String {
    tf(
        "notices.backdrop.set",
        "{name} is the backdrop: the screens show it where they were black.",
        &[("name", &bare_name(name))],
    )
}

/// What they say once there is none.
pub(crate) fn removed_words() -> &'static str {
    t("notices.backdrop.removed", "No backdrop: the screens are black when nothing is showing.")
}

/// What `sp backdrop set` was asked: the picture's file or name, and the options given.
#[derive(Debug, PartialEq, Eq)]
struct SetAsked {
    picture: String,
    fit: Option<ImageFit>,
    keep: Option<bool>,
}

/// How a new backdrop was asked for: its Size and Always Stays Up, where they were said (else
/// those of the one before).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Asked {
    fit: Option<ImageFit>,
    keep: Option<bool>,
}

/// The backdrop as `sp backdrop` gives it to scripts.
fn json(backdrop: Option<&Backdrop>, missing: bool) -> serde_json::Value {
    match backdrop {
        Some(backdrop) => serde_json::json!({
            "name": backdrop.bare_name(),
            "size": if backdrop.drawn_fit() == ImageFit::Fit { "fit" } else { "fill" },
            "keep": backdrop.keep,
            "missing": missing,
        }),
        None => serde_json::Value::Null,
    }
}

/// Reads the words after `backdrop set`: `<file or media name> [--fit|--fill] [--keep|--no-keep]`.
fn set_asked(words: &[String]) -> Result<SetAsked, String> {
    let mut asked = SetAsked { picture: String::new(), fit: None, keep: None };
    let mut name: Vec<&str> = Vec::new();
    for word in words {
        match word.as_str() {
            "--fit" => asked.fit = Some(ImageFit::Fit),
            "--fill" => asked.fit = Some(ImageFit::Fill),
            "--keep" => asked.keep = Some(true),
            "--no-keep" => asked.keep = Some(false),
            option if option.starts_with("--") => {
                return Err(format!(
                    "backdrop set has no option {option}. It takes --fit, --fill, --keep and --no-keep."
                ));
            }
            word => name.push(word),
        }
    }
    asked.picture = name.join(" ");
    Ok(asked)
}

impl crate::App {
    /// Makes a picture file the backdrop once it has been copied, on a thread of its own: until
    /// then the backdrop there is stays. `name` is what it is called and `item` the bin's item it
    /// is; its Size and Always Stays Up are as asked, else those of the one before. What came of
    /// it is the reply to the command, or else a notice when it can't be.
    pub(crate) fn bring_backdrop(&mut self, source: &Path, name: &str, item: Option<Uuid>, asked: Asked) -> u64 {
        let (source, name) = (source.to_owned(), name.to_owned());
        let called =
            if name.is_empty() { crate::images::source_file_name(&source).unwrap_or_default() } else { name.clone() };
        let work = move || {
            let folder = folder().ok_or_else(|| {
                t("notices.backdrop.no_folder", "SoftPresenter has no folder to keep the backdrop\u{2019}s picture in.")
                    .to_owned()
            })?;
            make_in(&folder, &source, &name, item, None)
        };
        let by = self.history.by.clone();
        let job = self.bringing.start(vec![called], work, move |app, job, made| {
            // Its step for Undo is whoever's asked for it.
            app.keep_removed();
            app.history.by = by;
            let set = made.and_then(|made| app.set_backdrop(job, made, asked));
            app.keep_removed();
            app.history.by = crate::By::Computer;
            if let Some(running) = app.running.as_mut() {
                running.home_window.request_redraw();
            }
            app.answer_brought(job, set);
        });
        self.backdrop_coming = Some(job);
        job
    }

    /// Makes a picture just copied (`job`) the backdrop, kept, a step Undo takes back. One asked
    /// for before another, or before the backdrop was taken away, comes too late: its copy goes.
    fn set_backdrop(&mut self, job: u64, mut made: Backdrop, asked: Asked) -> Result<crate::control::Reply, String> {
        if self.backdrop_coming != Some(job) || self.running.is_none() {
            if let Some(path) = made.path() {
                let _ = std::fs::remove_file(path);
            }
            return Err("The backdrop was changed again before that picture had been copied.".to_owned());
        }
        self.backdrop_coming = None;
        let Some(running) = self.running.as_mut() else { return Err("SoftPresenter is still starting.".to_owned()) };
        let state = &mut running.home_state;
        let was = state.backdrop.as_ref();
        made.fit = asked.fit.or(was.map(Backdrop::drawn_fit)).unwrap_or(ImageFit::Fill);
        made.keep = asked.keep.or(was.map(|was| was.keep)).unwrap_or(true);
        let said = set_words(&made.name);
        let data = serde_json::json!({ "backdrop": json(Some(&made), false) });
        let was = state.backdrop.replace(made.clone());
        state.backdrop_missing = false;
        state.removed.push(crate::removed::Removed::Backdrop { was: was.map(Box::new), now: Some(Box::new(made)) });
        Ok(crate::control::Reply::with(said, data))
    }

    /// Takes the backdrop away (a step Undo takes back). False when there was none.
    pub(crate) fn remove_backdrop(&mut self) -> bool {
        self.backdrop_coming = None;
        let Some(running) = self.running.as_mut() else { return false };
        let state = &mut running.home_state;
        let Some(was) = state.backdrop.take() else { return false };
        state.backdrop_missing = false;
        state.removed.push(crate::removed::Removed::Backdrop { was: Some(Box::new(was)), now: None });
        true
    }

    /// Carries out what the window asked of the backdrop.
    pub(crate) fn handle_backdrop_request(&mut self) {
        let Some(request) = self.running.as_mut().and_then(|r| r.home_state.backdrop_request.take()) else { return };
        match request {
            Request::Item(id) => {
                let Some(item) = self.show.media().iter().find(|item| item.id == id).cloned() else { return };
                // Its menu offers it for pictures only; asked for a video all the same, it says why.
                self.bring_backdrop(&item.path, &item.name, Some(item.id), Asked::default());
            }
            Request::File(path) => {
                self.bring_backdrop(&path, "", None, Asked::default());
            }
            Request::AskFile => {
                let window = crate::dialogs::Files::new(
                    crate::dialogs::Choose::File,
                    t("notices.dialog.backdrop", "Choose a Picture for the Backdrop"),
                )
                .filter(t("notices.dialog.filter.pictures", "Pictures"), &crate::media::PICTURES);
                self.ask(crate::dialogs::For::Backdrop, crate::dialogs::Window::Files(window));
            }
            Request::Remove => {
                self.remove_backdrop();
            }
        }
    }

    /// Brings the screens in line with the backdrop set: reads its picture (once, on a thread),
    /// tells the screens' thread when the picture or its Size changed, and notes a copy that is
    /// gone. Cheap when nothing changed, so it runs with every look at the screens.
    pub(crate) fn sync_backdrop(&mut self) {
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        self.backdrop_reader.want(state.backdrop.as_ref().map(|backdrop| (backdrop.id, backdrop.path())));
        self.backdrop_reader.take();
        let set = state.backdrop.as_ref().map(|backdrop| (backdrop.id, backdrop.drawn_fit()));
        let missing = set.is_some_and(|(id, _)| self.backdrop_reader.missing(id));
        let mut window = state.backdrop_missing != missing;
        state.backdrop_missing = missing;
        let shown = set.filter(|(id, _)| self.backdrop_reader.read(*id).is_some());
        let changed = shown != self.backdrop_sent;
        if changed {
            let told = shown.and_then(|(id, fit)| {
                self.backdrop_reader.read(id).map(|read| crate::output::Backdrop { picture: read.full.clone(), fit })
            });
            if let Some(output) = &running.output {
                output.send(crate::output::OutputMsg::Backdrop(told));
            }
            self.backdrop_sent = shown;
            // The small copy, for its card in Settings.
            state.backdrop_small =
                shown.and_then(|(id, _)| self.backdrop_reader.read(id).map(|read| (id, read.small.clone())));
            window = true;
        }
        if window {
            running.home_window.request_redraw();
        }
        if changed {
            // What pages are told (the status names the backdrop), and the Program preview.
            self.remote.stir();
            self.refresh_preview(crate::PreviewChange::AtOnce);
        }
    }

    /// The backdrop as `sp status` and the remote page are told of it: its name without its
    /// ending, and whether its picture is missing.
    pub(crate) fn backdrop_status(&self) -> Option<(String, bool)> {
        let state = &self.running.as_ref()?.home_state;
        state.backdrop.as_ref().map(|backdrop| (backdrop.bare_name(), state.backdrop_missing))
    }

    /// `sp backdrop`, `sp backdrop set <file or media name> [--fit|--fill] [--keep|--no-keep]`
    /// and `sp backdrop clear`.
    pub(crate) fn ctl_backdrop(&mut self, args: &[String]) -> Result<crate::control::Reply, String> {
        // `backdrop clear|remove|none`: by plan and apply.
        if let Some(done) = self.media_now(args) {
            return done;
        }
        use crate::control::Reply;
        match args.get(1).map(|word| word.to_lowercase()).as_deref() {
            None => {
                let state = self.running.as_ref().map(|running| &running.home_state);
                let missing = state.is_some_and(|state| state.backdrop_missing);
                let Some(backdrop) = state.and_then(|state| state.backdrop.as_ref()) else {
                    return Ok(Reply::with(removed_words().to_owned(), serde_json::json!({ "backdrop": null })));
                };
                let mut lines = vec![format!("Backdrop: {}", backdrop.bare_name())];
                if missing {
                    lines.push("The backdrop's picture is missing, so the screens are black.".to_owned());
                }
                lines.push(format!(
                    "Size: {}",
                    if backdrop.drawn_fit() == ImageFit::Fit { "fit inside the screen" } else { "fill the screen" }
                ));
                lines.push(
                    if backdrop.keep {
                        "Always stays up: on (it is here the next time SoftPresenter opens)"
                    } else {
                        "Always stays up: off (it goes when SoftPresenter quits)"
                    }
                    .to_owned(),
                );
                Ok(Reply::with(lines.join("\n"), serde_json::json!({ "backdrop": json(Some(backdrop), missing) })))
            }
            Some("set") => {
                let asked = set_asked(args.get(2..).unwrap_or_default())?;
                let how = Asked { fit: asked.fit, keep: asked.keep };
                let coming = if asked.picture.is_empty() {
                    // Only options: the backdrop there is, with another Size or Always Stays Up.
                    if asked.fit.is_none() && asked.keep.is_none() {
                        return Err("Which picture? Name a file, or a picture in the media bin.".to_owned());
                    }
                    if self.running.as_ref().is_none_or(|running| running.home_state.backdrop.is_none()) {
                        return Err("There is no backdrop to change. Name a picture to set one.".to_owned());
                    }
                    None
                } else if Path::new(&asked.picture).is_file() {
                    self.only_at_the_computer(crate::remote::policy::AtComputer::AddMedia)?;
                    Some(self.bring_backdrop(Path::new(&asked.picture), "", None, how))
                } else {
                    let at = crate::control::find_media(self.show.media(), &asked.picture)?;
                    let item = self.show.media()[at].clone();
                    if !item_is_picture(&item) {
                        return Err(format!(
                            "{} is not a picture, so it can't be the backdrop. The backdrop is a picture.",
                            item.name
                        ));
                    }
                    Some(self.bring_backdrop(&item.path, &item.name, Some(item.id), how))
                };
                // Copied while the window goes on: the reply waits for it.
                if coming.is_some() {
                    self.bringing.reply_due = coming.map(crate::bringing::Due::copy);
                    return Ok(crate::bringing::being_copied());
                }
                let state = &mut self.running.as_mut().ok_or("SoftPresenter is still starting.")?.home_state;
                let backdrop = state.backdrop.as_mut().ok_or("There is no backdrop.")?;
                if let Some(fit) = asked.fit {
                    backdrop.fit = fit;
                }
                if let Some(keep) = asked.keep {
                    backdrop.keep = keep;
                }
                let said = format!("Backdrop: {}", backdrop.bare_name());
                let data = serde_json::json!({ "backdrop": json(Some(&*backdrop), false) });
                Ok(Reply::with(said, data))
            }
            Some(other) => Err(format!(
                "backdrop has no {other}. Use: backdrop | backdrop set FILE-OR-MEDIA-NAME [--fit|--fill] [--keep|--no-keep] | backdrop clear"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(folder: &Path, name: &str) -> PathBuf {
        let path = folder.join(name);
        let mut pixels = image::RgbaImage::new(4, 2);
        pixels.pixels_mut().for_each(|pixel| *pixel = image::Rgba([200, 40, 10, 255]));
        pixels.save(&path).expect("a picture written");
        path
    }

    fn temp(name: &str) -> PathBuf {
        let folder = crate::test_folder::folder().join(format!("sp-backdrop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    #[test]
    fn a_backdrop_keeps_its_own_copy_which_outlives_the_original() {
        let folder = temp("copy");
        let source = png(&folder, "Ember.png");
        let kept_in = folder.join("Backdrop");
        let item = Uuid::new_v4();
        let made = make_in(&kept_in, &source, "Ember.png", Some(item), None).expect("made");
        assert_eq!((made.name.as_str(), made.bare_name().as_str()), ("Ember.png", "Ember"));
        assert_eq!((made.fit, made.keep, made.item), (ImageFit::Fill, true, Some(item)), "fills, and stays, at first");
        assert_eq!(made.file, format!("{}.png", made.id), "the copy is named by the backdrop's own id");
        assert!(made.is_item(item) && !made.is_item(Uuid::new_v4()));
        // The original deleted (or the bin's picture): the copy is still a picture.
        std::fs::remove_file(&source).expect("removed");
        let copy = kept_in.join(&made.file);
        assert!(crate::media::load_picture(&copy).is_ok(), "the copy reads");
        assert!(!kept_in.join(format!("{}.tmp", made.file)).exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn another_picture_keeps_size_and_always_stays_up_and_the_old_copy_goes_at_the_sweep() {
        let folder = temp("change");
        let (first, second) = (png(&folder, "One.png"), png(&folder, "Two.png"));
        let kept_in = folder.join("Backdrop");
        let mut was = make_in(&kept_in, &first, "One.png", None, None).expect("made");
        was.fit = ImageFit::Fit;
        was.keep = false;
        let now = make_in(&kept_in, &second, "", None, Some(&was)).expect("made");
        assert_eq!((now.fit, now.keep), (ImageFit::Fit, false), "kept from the one before");
        assert_eq!(now.name, "Two.png", "named by its file with no other name");
        assert_ne!(now.id, was.id);
        // Both copies are there (Undo can go back) until the sweep, which keeps the one in use.
        assert!(kept_in.join(&was.file).exists() && kept_in.join(&now.file).exists());
        std::fs::write(kept_in.join("cut-short.png.tmp"), b"half").expect("written");
        assert_eq!(sweep_in(&kept_in, &[now.file.as_str()]), 2);
        assert!(!kept_in.join(&was.file).exists() && kept_in.join(&now.file).exists());
        // Removed: nothing is left.
        assert_eq!(sweep_in(&kept_in, &[]), 1);
        assert_eq!(std::fs::read_dir(&kept_in).expect("the folder").count(), 0);
        assert_eq!(sweep_in(&folder.join("never made"), &[]), 0);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_a_picture_can_be_the_backdrop() {
        let folder = temp("kinds");
        let kept_in = folder.join("Backdrop");
        for name in ["Welcome.mp4", "Notes.txt", "Loop.mov"] {
            let path = folder.join(name);
            std::fs::write(&path, b"x").expect("written");
            assert!(!is_picture(&path));
            let refused = make_in(&kept_in, &path, name, None, None).expect_err("refused");
            assert!(refused.contains(name) && refused.contains("not a picture"), "{refused}");
        }
        assert!(!kept_in.exists(), "nothing was copied");
        assert!(is_picture(Path::new("Photo.JPG")) && is_picture(Path::new("a/b/Scan.heic")));
        // A picture that isn't there: said, and nothing is left behind.
        let gone = make_in(&kept_in, &folder.join("Gone.png"), "Gone.png", None, None).expect_err("refused");
        assert!(gone.contains("Gone.png"), "{gone}");
        // Nor is one that is no picture under a picture's name, which is said by that name.
        let broken = folder.join("Broken.png");
        std::fs::write(&broken, b"nothing a picture starts with").expect("written");
        let refused = make_in(&kept_in, &broken, "", None, None).expect_err("refused");
        assert!(refused.starts_with("Broken.png: not a picture"), "{refused}");
        assert_eq!(std::fs::read_dir(&kept_in).map_or(0, Iterator::count), 0);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_settings_keep_the_backdrop_and_a_file_from_before_it_loads_with_none() {
        use crate::home::HomeState;
        use crate::service::Prefs;
        // A settings file from before the backdrop, and one that never had one: none, and a
        // file written with none says nothing of it.
        let old: Prefs = serde_json::from_str(r#"{"columns":4,"dissolve":true}"#).expect("an old file reads");
        assert_eq!((old.backdrop.clone(), old.columns), (None, 4));
        assert!(!serde_json::to_string(&old).expect("written").contains("\"backdrop\":"));
        // One set is kept with the settings, and is there again at the next start.
        let id = Uuid::new_v4();
        let backdrop = Backdrop {
            id,
            file: format!("{id}.jpg"),
            name: "Candle.jpg".to_owned(),
            item: Some(Uuid::new_v4()),
            fit: ImageFit::Fit,
            keep: true,
        };
        let state = HomeState { backdrop: Some(backdrop.clone()), ..HomeState::default() };
        let written = serde_json::to_string(&state.prefs()).expect("written");
        let read: Prefs = serde_json::from_str(&written).expect("read");
        assert_eq!(read.backdrop.as_ref(), Some(&backdrop));
        let mut next = HomeState::default();
        next.apply_prefs(&read);
        assert_eq!(next.backdrop.as_ref(), Some(&backdrop));
        // With Always Stays Up off, a file that still names it (the app never got to quit)
        // starts with none.
        next.apply_prefs(&Prefs { backdrop: Some(Backdrop { keep: false, ..backdrop }), ..read });
        assert_eq!(next.backdrop, None);
    }

    #[test]
    fn backdrop_set_reads_a_name_of_several_words_and_its_options() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(
            set_asked(&words("Candle light.jpg --fit --no-keep")),
            Ok(SetAsked { picture: "Candle light.jpg".to_owned(), fit: Some(ImageFit::Fit), keep: Some(false) })
        );
        assert_eq!(
            set_asked(&words("--keep Ember")),
            Ok(SetAsked { picture: "Ember".to_owned(), fit: None, keep: Some(true) })
        );
        assert_eq!(
            set_asked(&words("--fill")).map(|asked| (asked.picture, asked.fit)),
            Ok((String::new(), Some(ImageFit::Fill)))
        );
        assert!(set_asked(&words("Ember --stretch")).expect_err("refused").contains("--stretch"));
    }

    #[test]
    fn always_stays_up_off_forgets_it_for_the_next_start_and_on_keeps_it() {
        let backdrop = Backdrop {
            id: Uuid::new_v4(),
            file: "a.png".to_owned(),
            name: "Ember.png".to_owned(),
            item: None,
            fit: ImageFit::Fill,
            keep: true,
        };
        assert_eq!(at_next_start(Some(backdrop.clone())), Some(backdrop.clone()));
        assert_eq!(at_next_start(Some(Backdrop { keep: false, ..backdrop })), None);
        assert_eq!(at_next_start(None), None);
    }

    #[test]
    fn settings_from_before_size_and_always_stays_up_fill_and_stay() {
        let id = Uuid::new_v4();
        let text = format!(r#"{{"id":"{id}","file":"{id}.jpg","name":"Ember.jpg"}}"#);
        let read: Backdrop = serde_json::from_str(&text).expect("read");
        assert_eq!((read.fit, read.keep, read.item), (ImageFit::Fill, true, None));
        let fit = Backdrop { fit: ImageFit::Fit, keep: false, item: Some(id), ..read };
        let back: Backdrop = serde_json::from_str(&serde_json::to_string(&fit).expect("written")).expect("read");
        assert_eq!(back, fit);
        // A name that would climb out of the folder names no file.
        assert_eq!(safe_name("../preferences.json"), None);
        assert_eq!(safe_name("a/b.png"), None);
        assert_eq!(safe_name("b.png"), Some("b.png"));
        assert_eq!(bare_name("Ember.jpg"), "Ember");
        assert_eq!(bare_name("Ember"), "Ember");
    }

    #[test]
    fn a_missing_copy_reads_as_missing_once_and_a_picture_as_read() {
        let folder = temp("reader");
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = woken.clone();
        let mut reader = Reader::new(move || {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        let wait = |reader: &mut Reader| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while !reader.take() {
                assert!(std::time::Instant::now() < until, "the reader never answered");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let gone = Uuid::new_v4();
        reader.want(Some((gone, Some(folder.join("gone.png")))));
        assert!(!reader.missing(gone), "not known yet");
        wait(&mut reader);
        assert!(reader.missing(gone) && reader.read(gone).is_none());
        // Asked for again and again (every pass of the app), it is not read again.
        reader.want(Some((gone, Some(folder.join("gone.png")))));
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!reader.take());
        assert_eq!(woken.load(std::sync::atomic::Ordering::SeqCst), 1, "read once");
        // Another, which is there.
        let there = Uuid::new_v4();
        reader.want(Some((there, Some(png(&folder, "There.png")))));
        assert!(!reader.missing(gone) && reader.read(there).is_none());
        wait(&mut reader);
        let read = reader.read(there).expect("read");
        assert_eq!((read.full.width(), read.full.height()), (4, 2));
        // None set: what was read is let go.
        reader.want(None);
        assert!(reader.read(there).is_none() && !reader.missing(there));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A picture of one colour, large enough to wait for its turn however it is read.
    fn large(folder: &Path) -> PathBuf {
        const SIDE: u32 = 5100;
        let pixels = SIDE * SIDE * 3;
        let mut start = b"BM".to_vec();
        start.extend((54 + pixels).to_le_bytes());
        start.extend([0; 4]);
        for number in [54, 40, SIDE, SIDE, 1 | (24 << 16), 0, pixels, 2835, 2835, 0, 0] {
            start.extend(number.to_le_bytes());
        }
        let path = folder.join("Large.bmp");
        std::fs::write(&path, start).expect("written");
        let file = std::fs::OpenOptions::new().write(true).open(&path).expect("opened");
        file.set_len(u64::from(54 + pixels)).expect("as long as it says");
        path
    }

    /// Taken off while it is still being read, and brought back by Undo with the id it had: the
    /// first reading, given up, isn't taken for the answer of the second.
    #[test]
    fn a_backdrop_brought_back_while_it_was_being_read_is_never_missing() {
        use crate::picture_reading::{Bounds, turn};
        let folder = temp("back");
        let (id, path) = (Uuid::new_v4(), large(&folder));
        let mut reader = Reader::new(|| {});
        let held = turn(256 * 1024 * 1024, &Bounds { free: || None, ..Bounds::default() }).expect("given");
        assert!(held.is_some());
        let time_to_get_in_line = std::time::Duration::from_millis(200);
        reader.want(Some((id, Some(path.clone()))));
        std::thread::sleep(time_to_get_in_line);
        reader.want(None);
        reader.want(Some((id, Some(path))));
        // The first has given up its place by now; the second still waits.
        std::thread::sleep(time_to_get_in_line);
        assert!(!reader.take() && !reader.missing(id), "the first's end is nobody's answer");
        drop(held);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !reader.take() {
            assert!(std::time::Instant::now() < until, "the reader never answered");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(reader.read(id).is_some() && !reader.missing(id));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
