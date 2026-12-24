//! Pictures placed on slides. Pictures are kept in the library, so a song keeps its pictures
//! when the original file is moved or deleted.

use std::path::{Path, PathBuf};

use crate::i18n::{t, tf};

/// The Images folder in the app's data folder.
pub(crate) fn folder() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("Images"))
}

/// Where a picture object's file is: a whole path as it is; `Media/<name>` in the library's
/// Media folder (a video brought in by a song pack); otherwise a name in the Images folder. A
/// name that would climb out of those folders (`..`) is nothing.
///
/// `/Users/...` is a whole path on Windows too, though it has no drive and so isn't absolute there:
/// a library brought over from a Mac names files so, and they are missing, not nothing.
pub fn resolve(file: &str) -> Option<PathBuf> {
    let path = Path::new(file);
    if file.is_empty() {
        return None;
    }
    // (Not `has_root`: Windows has spellings beginning so that lead to another computer or a device.)
    let as_on_a_mac = file.starts_with('/') && !matches!(file.as_bytes().get(1), Some(b'/' | b'\\' | b'?'));
    if path.is_absolute() || as_on_a_mac {
        return Some(path.to_path_buf());
    }
    if !path.components().all(|part| matches!(part, std::path::Component::Normal(_))) {
        return None;
    }
    match file.strip_prefix(crate::pack::MEDIA_PREFIX) {
        Some(name) => crate::bible_store::data_dir().map(|dir| dir.join("Media").join(name)),
        None => folder().map(|dir| dir.join(file)),
    }
}

/// What an object names a file of the library's Images or Media folder by ([`resolve`]); none for a file
/// anywhere else, which is named by its whole path.
pub fn library_name(path: &Path) -> Option<String> {
    let images = folder()?;
    let within = |folder: &Path| relative_name(path, folder);
    within(&images).or_else(|| within(&images.parent()?.join("Media")).map(in_media))
}

/// A file's name from a folder of the library it is in, as objects spell it.
fn relative_name(path: &Path, folder: &Path) -> Option<String> {
    let file = path.strip_prefix(folder).ok()?;
    file.components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
        .then(|| file.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
}

fn in_media(file: String) -> String {
    format!("{}{file}", crate::pack::MEDIA_PREFIX)
}

/// Whether an object shows this file: a video placed on a slide is named by its whole path, and
/// stays where it is.
pub fn shows_file(object: &sp_model::Object, path: &Path) -> bool {
    matches!(&object.kind, sp_model::ObjectKind::Image { file, .. } if resolve(file).as_deref() == Some(path))
}

/// Whether an object of the slide shows this file ([`shows_file`]).
pub fn on_slide(slide: &sp_model::Slide, path: &Path) -> bool {
    slide.objects.iter().any(|object| shows_file(object, path))
}

/// Reads the picture a picture object names, for the renderer, as large as the screens need.
pub fn load(file: &str) -> Option<sp_render::Picture> {
    resolve(file)
        .and_then(|path| for_a_slide(crate::media::read_for_screens(&path, &crate::picture_reading::Wanted::default())))
}

/// One this computer hadn't the memory for just then is asked for again, not kept as missing.
fn for_a_slide(read: Result<sp_render::Picture, crate::media::Unread>) -> Option<sp_render::Picture> {
    if read.as_ref().is_err_and(|unread| unread.passing) {
        sp_render::read_it_later();
    }
    read.ok()
}

/// Reads the picture a picture object names no larger than `max_side` on its longer side, for
/// the renderer's small copies (thumbnails): decoded at that size, never whole.
pub fn load_at(file: &str, max_side: u32) -> Option<sp_render::Picture> {
    resolve(file).and_then(|path| {
        for_a_slide(crate::media::read_picture(&path, max_side, false, &crate::picture_reading::Wanted::default()))
    })
}

/// A picture copied into the Images folder: its name there, a name for the object, and its size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub file: String,
    /// What the object is called: never with the ending of its file, whichever way it comes.
    pub name: String,
    /// What its file is called: the name in the media bin, for one that comes from there.
    pub file_name: Option<String>,
    pub width: u32,
    pub height: u32,
}

impl Imported {
    pub fn object(&self) -> sp_model::Object {
        let mut object = sp_model::Object::image(self.file.clone(), self.name.clone(), self.width, self.height);
        if let sp_model::ObjectKind::Image { file_name, .. } = &mut object.kind {
            file_name.clone_from(&self.file_name);
        }
        object
    }
}

/// A slide made of one picture or video, with its box across the whole slide.
pub fn whole_slide(mut picture: sp_model::Object) -> sp_model::Slide {
    picture.frame = Some(sp_model::WHOLE_SLIDE);
    sp_model::Slide::new(vec![picture])
}

/// A slide of a picture added from the media bin. Fill its box even when the picture has
/// another aspect ratio.
pub fn media_slide(imported: Imported) -> sp_model::Slide {
    let mut picture = imported.object();
    if let sp_model::ObjectKind::Image { fit, .. } = &mut picture.kind {
        *fit = sp_model::ImageFit::Fill;
    }
    whole_slide(picture)
}

/// The slides media dragged from the bin into a song make, in the order given, and a sentence
/// for each item that couldn't make one: it is left out, and the others go in. A picture is
/// in the library, as brought with it, and fills a slide of its own, labelled with its name in the
/// bin as a video's slide is ([`crate::home::media_slide_label`]); a video is linked to its bin
/// item ([`crate::home::linked_media_slide`]), so it plays as the item is set to there, looping
/// or not and fitted as it is, and nothing of it is read now.
pub fn dropped_media_slides(
    items: impl IntoIterator<Item = (sp_model::MediaItem, Option<Result<Brought, String>>)>,
) -> (Vec<sp_model::Slide>, Vec<String>) {
    let mut slides = Vec::new();
    let mut problems = Vec::new();
    for (item, brought) in items {
        match brought {
            None => slides.push(crate::home::linked_media_slide(&item)),
            Some(Ok(picture)) => {
                let label = Some(crate::home::media_slide_label(&item));
                slides.push(sp_model::Slide { label, ..media_slide(picture.keep()) });
            }
            Some(Err(problem)) => problems.push(problem),
        }
    }
    (slides, problems)
}

/// Whether an item of the media bin is shown from its bin item and not kept in the library: a
/// video, or a video input.
pub fn stays_linked(item: &sp_model::MediaItem) -> bool {
    item.ndi.is_some() || crate::media::is_video(&item.path)
}

/// The files made in the library that nothing shows yet, so that none of them is taken for one kept
/// there ([`crate::pack::same_file_in`]): it goes again if what it is for has gone.
static NOT_KEPT_YET: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

fn not_kept_yet() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    NOT_KEPT_YET.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether a file of the library's is a copy that nothing shows yet, or one still being written.
pub(crate) fn is_not_kept_yet(file: &Path) -> bool {
    file.extension().is_some_and(|ending| ending == "tmp") || not_kept_yet().iter().any(|made| made == file)
}

/// A file made in the library for something that may not come to be: deleted again with the last
/// that holds it, unless it was kept.
#[derive(Debug)]
pub struct Made {
    path: PathBuf,
    kept: std::sync::atomic::AtomicBool,
}

impl Made {
    /// Called before the file is there to be found.
    pub fn new(path: PathBuf) -> std::sync::Arc<Made> {
        not_kept_yet().push(path.clone());
        std::sync::Arc::new(Made { path, kept: Default::default() })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Something shows it from now on. True the first time.
    pub fn keep(&self) -> bool {
        let first = !self.kept.swap(true, std::sync::atomic::Ordering::Relaxed);
        if first {
            not_kept_yet().retain(|made| *made != self.path);
        }
        first
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        if !*self.kept.get_mut() {
            let _ = std::fs::remove_file(&self.path);
            not_kept_yet().retain(|made| *made != self.path);
        }
    }
}

/// A picture or video brought in, with the copy made of it, if one was: that is deleted again
/// unless the picture is kept ([`Brought::keep`]), so none is left that nothing shows.
#[derive(Debug)]
pub struct Brought {
    picture: Imported,
    made: Option<std::sync::Arc<Made>>,
}

impl Brought {
    /// The picture, for what shows it from now on.
    pub fn keep(self) -> Imported {
        if let Some(made) = &self.made {
            made.keep();
        }
        self.picture
    }

    /// What is brought in, to work out what it becomes; it is kept once that is put.
    pub fn picture(&self) -> &Imported {
        &self.picture
    }
}

impl From<Imported> for Brought {
    /// One that is there already.
    fn from(picture: Imported) -> Brought {
        Brought { picture, made: None }
    }
}

/// Copies a picture into the Images folder under a name of its own; one of the media bin
/// (`bin_name`, the name the operator sees there) is the file kept already, if there is one. A
/// video stays where it is. The error is a sentence for the operator. Never on the window's
/// thread (see `bringing`).
pub fn bring(path: &Path, bin_name: Option<&str>) -> Result<Brought, String> {
    bring_into(path, bin_name, folder)
}

/// What an object made of an item of the media bin is called: the item's name without the ending
/// of a picture or a video, as one made of a file is. Any other dot is part of the name
/// (`Psalm 1.5`).
fn object_name(bin_name: &str) -> String {
    let name = Path::new(bin_name);
    match name.file_stem().filter(|_| crate::media::is_media(name)) {
        Some(stem) => stem.to_string_lossy().into_owned(),
        None => bin_name.to_owned(),
    }
}

/// A video of the media bin for a box of its own, in the shape of its still, or, when it plays
/// though none could be read, in the shape most videos have: it stays where it is, so nothing of
/// it is read.
pub fn linked_video(item: &sp_model::MediaItem, still: Option<&sp_render::Picture>) -> Imported {
    let (width, height) = still.map_or((1920, 1080), |still| (still.width(), still.height()));
    Imported {
        file: item.path.to_string_lossy().into_owned(),
        name: object_name(&item.name),
        file_name: Some(item.name.clone()),
        width,
        height,
    }
}

/// Deletes what copies cut short left in the Images folder (the app was ended part-way): none is
/// written to for a minute.
pub fn clear_cut_short(images: &Path) {
    let Ok(entries) = std::fs::read_dir(images) else { return };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > std::time::Duration::from_secs(60)));
        if old && entry.path().extension().is_some_and(|ending| ending == "tmp") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The name of a bin picture already kept in the library, either by path or by contents. Never
/// one sent from a page (`media::UPLOADS`): its file goes with its item in the bin, so a slide
/// that named it would lose its picture. It is copied into the Images folder as any other.
fn kept_picture(path: &Path, images: &Path) -> Option<String> {
    let media = images.parent()?.join("Media");
    let sent = crate::media::is_sent(path, &media.join(crate::media::UPLOADS));
    let matching = |dir| {
        crate::pack::same_file_in(dir, path).filter(|file| {
            let path = Path::new(file);
            crate::media::is_media(path) && !crate::media::is_video(path)
        })
    };
    relative_name(path, images)
        .or_else(|| relative_name(path, &media).filter(|_| !sent).map(in_media))
        .or_else(|| matching(images))
        .or_else(|| matching(media.as_path()).map(in_media))
}

fn bring_into(
    path: &Path,
    bin_name: Option<&str>,
    folder: impl FnOnce() -> Option<PathBuf>,
) -> Result<Brought, String> {
    let file_name = bin_name.map(str::to_owned).or_else(|| source_file_name(path));
    let name = |fallback: &str| {
        bin_name.map_or_else(
            || path.file_stem().map_or_else(|| fallback.to_owned(), |stem| stem.to_string_lossy().into_owned()),
            object_name,
        )
    };
    // A video stays where it is (they can be large) and is named by its whole path; its still
    // gives its shape.
    if crate::media::is_video(path) {
        let still = crate::media::load_picture(path)?;
        let file = path.to_string_lossy().into_owned();
        let (width, height) = (still.width(), still.height());
        return Ok(Imported { file, name: name("Video"), file_name, width, height }.into());
    }
    let (width, height) = measure(path)?;
    let dir = folder().ok_or_else(|| {
        t("notices.images.no_place", "Could not find where to keep pictures on this computer.").to_owned()
    })?;
    if bin_name.is_some()
        && let Some(file) = kept_picture(path, &dir)
    {
        return Ok(Imported { file, name: name("Picture"), file_name, width, height }.into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| {
        tf("notices.images.no_folder", "Could not make the Images folder: {error}", &[("error", &e.to_string())])
    })?;
    let ending = path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
    let file = format!("{}{ending}", sp_model::Uuid::new_v4());
    // (Noted before it is there to be found, and let go of as this is, when the copy fails.)
    let made = Some(Made::new(dir.join(&file)));
    let picture = Imported { file, name: name("Picture"), file_name, width, height };
    let brought = Brought { picture, made };
    copy_into(path, &dir, &brought.picture.file)?;
    Ok(brought)
}

pub(crate) fn source_file_name(path: &Path) -> Option<String> {
    path.file_name().map(|name| name.to_string_lossy().into_owned())
}

/// How big a picture is, in pixels, the way up the camera held it. A picture in a format only
/// the system reads (HEIC, TIFF...) is measured by the system. Only the file's start is read.
#[track_caller]
pub fn measure(path: &Path) -> Result<(u32, u32), String> {
    let shown = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let size = crate::media::picture_size(path);
    size.map_err(|e| {
        tf(
            "notices.images.not_picture",
            "{name}: not a picture SoftPresenter can open ({error}).",
            &[("name", &shown), ("error", &e.to_string())],
        )
    })
}

/// Copies a picture into a folder under a name.
#[track_caller]
pub fn copy_into(path: &Path, folder: &Path, file: &str) -> Result<(), String> {
    crate::bringing::window_reads("a file copied into the library");
    let shown = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    // Copied under another name and then renamed, so a quit part way never leaves a picture that
    // is there but cut short.
    let writing = folder.join(format!("{file}.tmp"));
    std::fs::copy(path, &writing).and_then(|_| std::fs::rename(&writing, folder.join(file))).map_err(|e| {
        let _ = std::fs::remove_file(&writing);
        tf(
            "notices.images.not_copied",
            "Could not copy {name}: {error}",
            &[("name", &shown), ("error", &e.to_string())],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of the library is named as an object names it, and that name leads back to it.
    #[test]
    fn a_file_of_the_library_has_the_name_objects_give_it() {
        let Some(images) = folder() else { return };
        let media = images.with_file_name("Media");
        let loops = media.join("Loops").join("Harbour.jpg");
        let named = [(images.join("Harbour.jpg"), "Harbour.jpg"), (loops, "Media/Loops/Harbour.jpg")];
        for (path, name) in named {
            assert_eq!(library_name(&path).as_deref(), Some(name));
            assert_eq!(resolve(name), Some(path));
        }
        assert_eq!(library_name(Path::new("/x/Harbour.jpg")), None);
    }

    /// A video of the bin goes on the slide by its still: its file, which isn't even there, is
    /// never opened, so the window waits for no FFmpeg.
    #[test]
    fn a_bin_video_goes_on_the_slide_without_its_file_being_read() {
        let path = PathBuf::from("/nowhere/Waves.mp4");
        let item = sp_model::MediaItem::new("Waves".to_owned(), path.clone());
        let still = sp_render::Picture::from_rgba(64, 36, vec![255; 64 * 36 * 4]).unwrap();
        let video = linked_video(&item, Some(&still));
        assert_eq!((video.file.as_str(), video.name.as_str()), (path.to_str().unwrap(), "Waves"));
        assert_eq!((video.width, video.height, video.file_name.as_deref()), (64, 36, Some("Waves")));
        // One that plays though no still of it can be read has the shape of most.
        let plays = linked_video(&item, None);
        assert_eq!((plays.width, plays.height), (1920, 1080));
    }

    #[test]
    fn imports_keep_source_and_bin_names_separate_from_storage() {
        let dir = crate::test_folder::folder().join(format!("sp-image-name-{}", sp_model::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Sunday Morning.png");
        image::RgbImage::from_pixel(16, 9, image::Rgb([10, 20, 30])).save(&path).unwrap();
        for (bin_name, expected) in [(None, "Sunday Morning.png"), (Some("Welcome screen"), "Welcome screen")] {
            let imported = bring_into(&path, bin_name, || Some(dir.join("Images"))).unwrap().keep();
            let saved = serde_json::to_value(imported.object()).unwrap();
            let restored: sp_model::Object = serde_json::from_value(saved).unwrap();
            let sp_model::ObjectKind::Image { file, file_name, .. } = restored.kind else {
                panic!("a picture");
            };
            assert_eq!(file_name.as_deref(), Some(expected));
            assert_ne!(file, "Sunday Morning.png");
            assert!(dir.join("Images").join(file).is_file());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A picture or a video is called the same on a slide whichever way it comes there: by its
    /// name without the ending. What its file is called stays whole.
    #[test]
    fn an_object_is_called_the_same_whichever_way_its_file_comes() {
        let dir = crate::test_folder::folder().join(format!("sp-image-called-{}", sp_model::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Green.png");
        image::RgbImage::from_pixel(16, 9, image::Rgb([20, 200, 20])).save(&path).unwrap();
        for bin_name in [None, Some("Green.png")] {
            let picture = bring_into(&path, bin_name, || Some(dir.join("Images"))).unwrap().keep();
            assert_eq!((picture.name.as_str(), picture.file_name.as_deref()), ("Green", Some("Green.png")));
        }
        std::fs::remove_dir_all(dir).unwrap();
        let item = sp_model::MediaItem::new("Waves.mp4".to_owned(), PathBuf::from("/nowhere/Waves.mp4"));
        let video = linked_video(&item, None);
        assert_eq!((video.name.as_str(), video.file_name.as_deref()), ("Waves", Some("Waves.mp4")));
        // A name given in the bin is kept whole, with a dot of its own.
        assert_eq!(
            ["Welcome screen", "Psalm 1.5", "Dawn.JPG"].map(object_name),
            ["Welcome screen", "Psalm 1.5", "Dawn"]
        );
    }

    /// A copy that nothing shows yet is deleted again if what it is for has gone, so a second add
    /// of the same picture makes its own; once it is kept, the next add uses it.
    #[test]
    fn a_copy_not_kept_yet_is_nobody_elses() {
        let dir = crate::test_folder::folder().join(format!("sp-image-taken-{}", sp_model::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Red.png");
        image::RgbImage::from_pixel(16, 9, image::Rgb([200, 20, 30])).save(&path).unwrap();
        let bring = || bring_into(&path, Some("Red.png"), || Some(dir.join("Images"))).unwrap();
        let (first, second) = (bring(), bring());
        assert_ne!(first.picture.file, second.picture.file);
        assert!(crate::pack::same_file_in(&dir.join("Images"), &path).is_none(), "nor a song pack's");
        drop(first);
        let second = second.keep();
        assert!(dir.join("Images").join(&second.file).is_file());
        assert_eq!(bring().keep().file, second.file);
        assert!(dir.join("Images").join(&second.file).is_file(), "one kept before isn't deleted");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A picture sent from a page goes with its item in the bin, so one put on a slide from there
    /// is a copy of the slide's own; any other picture in the library's Media folder is named
    /// where it is.
    #[test]
    fn a_picture_sent_from_a_page_is_copied_for_a_slide() {
        let dir = crate::test_folder::folder().join(format!("sp-image-sent-{}", sp_model::Uuid::new_v4()));
        let sent = dir.join("Media").join(crate::media::UPLOADS).join("Sky.png");
        let kept = dir.join("Media").join("Sea.png");
        std::fs::create_dir_all(sent.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(16, 9, image::Rgb([10, 20, 30])).save(&sent).unwrap();
        image::RgbImage::from_pixel(16, 9, image::Rgb([30, 20, 10])).save(&kept).unwrap();
        let placed = |path: &Path| bring_into(path, Some("Sky"), || Some(dir.join("Images"))).unwrap().keep().file;
        let file = placed(&sent);
        assert!(!file.contains('/') && dir.join("Images").join(&file).is_file(), "{file}");
        assert_eq!(placed(&sent), file, "the same picture again is the copy there");
        assert_eq!(placed(&kept), "Media/Sea.png");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn media_dropped_in_a_song_links_its_videos_and_leaves_out_only_what_cannot_be_added() {
        let item = |name: &str| sp_model::MediaItem::new(name.to_owned(), Path::new("nowhere").join(name));
        let mut clip = item("Announcements.mp4");
        (clip.looping, clip.fit) = (false, sp_model::ImageFit::Fit);
        let kept = |name: &str| {
            let picture = Imported {
                file: format!("kept-{name}"),
                name: name.to_owned(),
                file_name: Some(name.to_owned()),
                width: 16,
                height: 9,
            };
            Some(Ok(Brought::from(picture)))
        };
        assert!(stays_linked(&clip) && !stays_linked(&item("first.png")), "a video is never read");
        let broken = || Some(Err("broken.png: not a picture SoftPresenter can open.".to_owned()));
        let (slides, problems) = dropped_media_slides([
            (item("first.png"), kept("first.png")),
            (clip.clone(), None),
            (item("broken.png"), broken()),
            (item("second.jpg"), kept("second.jpg")),
        ]);
        // The one that can't be added is said; the others go in, in their order.
        assert_eq!(problems, ["broken.png: not a picture SoftPresenter can open."]);
        assert_eq!(slides.len(), 3);
        for (slide, kept) in [(&slides[0], "kept-first.png"), (&slides[2], "kept-second.jpg")] {
            let [object] = slide.objects.as_slice() else { panic!("one picture") };
            assert_eq!(object.frame, Some(sp_model::WHOLE_SLIDE));
            assert!(
                matches!(&object.kind, sp_model::ObjectKind::Image { file, fit: sp_model::ImageFit::Fill, .. } if file == kept)
            );
            assert!(slide.actions.is_empty());
        }
        // Each picture's slide is labelled with its name in the bin, as the video's is.
        assert_eq!(slides[0].label.as_deref(), Some("first"));
        assert_eq!(slides[2].label.as_deref(), Some("second"));
        // The video shows its bin item, which keeps its own loop and fit: no box of its own.
        let video = &slides[1];
        assert!(video.objects.is_empty());
        assert_eq!(video.actions, [sp_model::ShowAction::Media { id: clip.id }]);
        assert_eq!(video.label.as_deref(), Some("Announcements"));
        // Nothing can be added: no slides, each said.
        let (slides, problems) = dropped_media_slides([(item("broken.png"), broken())]);
        assert_eq!((slides.len(), problems.len()), (0, 1));
    }

    #[test]
    fn bin_pictures_reuse_files_already_kept_in_the_library() {
        let dir = crate::test_folder::folder().join(format!("sp-bin-picture-{}", sp_model::Uuid::new_v4()));
        let images = dir.join("Images");
        let media = dir.join("Media");
        std::fs::create_dir_all(&media).unwrap();
        let path = dir.join("picture.png");
        image::RgbImage::from_pixel(16, 9, image::Rgb([10, 20, 30])).save(&path).unwrap();
        let import =
            |path: &Path| bring_into(path, Some("Picture in the bin"), || Some(images.clone())).unwrap().keep();
        let first = import(&path);
        assert_eq!(import(&path), first);
        assert_eq!(import(&images.join(&first.file)), first);
        let managed = media.join("picture.png");
        std::fs::copy(&path, &managed).unwrap();
        assert_eq!(import(&managed).file, "Media/picture.png");
        assert_eq!(std::fs::read_dir(images).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A copy that nothing came to show is deleted again; one kept, one that was there already and
    /// the file it was made of stay. A copy cut short goes, but not one just begun.
    #[test]
    fn a_copy_nothing_shows_does_not_stay() {
        let dir = crate::test_folder::folder().join(format!("sp-brought-{}", sp_model::Uuid::new_v4()));
        let images = dir.join("Images");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("picture.png");
        image::RgbImage::from_pixel(16, 9, image::Rgb([10, 20, 30])).save(&path).unwrap();
        let bring = || bring_into(&path, Some("Picture"), || Some(images.clone())).unwrap();
        let copies = || std::fs::read_dir(&images).unwrap().count();
        drop(bring());
        assert_eq!(copies(), 0);
        let kept = bring().keep();
        assert_eq!(copies(), 1);
        // The same picture again is the copy kept, which stays when this one isn't wanted.
        drop(bring());
        assert!(images.join(&kept.file).is_file() && path.is_file());
        // A picture that can't be copied leaves nothing part written.
        assert!(copy_into(&dir.join("gone.png"), &images, "b.png").is_err());
        assert_eq!(copies(), 1);
        let cut_short = images.join("cut.png.tmp");
        std::fs::write(&cut_short, b"half").unwrap();
        clear_cut_short(&images);
        assert!(cut_short.is_file(), "it may still be written");
        let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
        std::fs::File::options().write(true).open(&cut_short).unwrap().set_modified(earlier).unwrap();
        clear_cut_short(&images);
        assert!(!cut_short.exists() && copies() == 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_whole_path_is_kept_and_a_name_is_looked_for_in_the_images_folder() {
        // A whole path as each system writes one.
        let whole = if cfg!(windows) { r"C:\pictures\logo.png" } else { "/pictures/logo.png" };
        assert_eq!(resolve(whole), Some(PathBuf::from(whole)));
        // And as a Mac writes one, on every system.
        for whole in ["/Users/Anna/Pictures/Waves.mp4", "/pictures/logo.png"] {
            assert_eq!(resolve(whole), Some(PathBuf::from(whole)));
        }
        assert_eq!(resolve("../logo.png"), None);
        #[cfg(windows)]
        for odd in [r"\??\UNC\server\share\logo.png", r"\logo.png", "/??/logo.png", "C:logo.png"] {
            assert_eq!(resolve(odd), None, "{odd}");
        }
        if let Some(found) = resolve("abc.png") {
            assert!(found.ends_with("Images/abc.png"), "{found:?}");
        }
        assert!(bring(Path::new("/nowhere/none.png"), None).unwrap_err().starts_with("none.png:"));
    }
}
