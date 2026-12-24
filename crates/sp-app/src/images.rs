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
pub fn resolve(file: &str) -> Option<PathBuf> {
    let path = Path::new(file);
    if file.is_empty() {
        return None;
    }
    if path.is_absolute() {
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
    pub name: String,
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
/// kept in the library (by `import`) and fills a slide of its own, labelled with its name in the
/// bin as a video's slide is ([`crate::home::media_slide_label`]); a video is linked to its bin
/// item ([`crate::home::linked_media_slide`]), so it plays as the item is set to there, looping
/// or not and fitted as it is, and nothing of it is read now.
pub fn dropped_media_slides<'a>(
    items: impl IntoIterator<Item = &'a sp_model::MediaItem>,
    import: impl Fn(&sp_model::MediaItem) -> Result<Imported, String>,
) -> (Vec<sp_model::Slide>, Vec<String>) {
    let mut slides = Vec::new();
    let mut problems = Vec::new();
    for item in items {
        if item.ndi.is_some() || crate::media::is_video(&item.path) {
            slides.push(crate::home::linked_media_slide(item));
            continue;
        }
        match import(item) {
            Ok(picture) => {
                let label = Some(crate::home::media_slide_label(item));
                slides.push(sp_model::Slide { label, ..media_slide(picture) });
            }
            Err(problem) => problems.push(problem),
        }
    }
    (slides, problems)
}

/// Copies a picture into the Images folder under a name of its own. The error is a sentence for
/// the operator.
pub fn import(path: &Path) -> Result<Imported, String> {
    import_into(path, None, folder)
}

/// Brings in a bin item under the name the operator sees in the bin.
pub fn import_from_bin(item: &sp_model::MediaItem) -> Result<Imported, String> {
    import_into(&item.path, Some(&item.name), folder)
}

/// An item of the media bin for the slide in the editor. A video stays where it is and takes the
/// shape of its `still`, read when it came into the bin, so nothing of it is read now (that would
/// start FFmpeg while the window and Clear wait); `why` says why it can't be shown. One that plays
/// `without` a still, as none could be read, takes the shape most videos have. A picture is brought in
/// ([`import_from_bin`]).
pub fn for_the_editor(
    item: &sp_model::MediaItem,
    still: Option<&sp_render::Picture>,
    without: bool,
    why: impl FnOnce() -> Option<String>,
) -> Result<Imported, String> {
    if !crate::media::is_video(&item.path) {
        return import_from_bin(item);
    }
    let (width, height) = match (still, why) {
        (Some(still), _) => (still.width(), still.height()),
        (None, why) => match why() {
            Some(why) => return Err(why),
            None if without => (1920, 1080),
            None => {
                return Err(tf(
                    "notices.images.not_read_yet",
                    "{name}: its picture hasn\u{2019}t been read yet. Try again in a moment.",
                    &[("name", &item.name)],
                ));
            }
        },
    };
    Ok(Imported {
        file: item.path.to_string_lossy().into_owned(),
        name: item.name.clone(),
        file_name: Some(item.name.clone()),
        width,
        height,
    })
}

/// The name of a bin picture already kept in the library, either by path or by contents. Never
/// one sent from a page (`media::UPLOADS`): its file goes with its item in the bin, so a slide
/// that named it would lose its picture. It is copied into the Images folder as any other.
fn kept_picture(path: &Path, images: &Path) -> Option<String> {
    let media = images.parent()?.join("Media");
    let sent = crate::media::is_sent(path, &media.join(crate::media::UPLOADS));
    let relative = |dir| {
        let file = path.strip_prefix(dir).ok()?;
        file.components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
            .then(|| file.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
    };
    let matching = |dir| {
        crate::pack::same_file_in(dir, path).filter(|file| {
            let path = Path::new(file);
            crate::media::is_media(path) && !crate::media::is_video(path)
        })
    };
    let in_media = |file| format!("{}{file}", crate::pack::MEDIA_PREFIX);
    relative(images)
        .or_else(|| relative(media.as_path()).filter(|_| !sent).map(in_media))
        .or_else(|| matching(images))
        .or_else(|| matching(media.as_path()).map(in_media))
}

fn import_into(
    path: &Path,
    bin_name: Option<&str>,
    folder: impl FnOnce() -> Option<PathBuf>,
) -> Result<Imported, String> {
    let file_name = bin_name.map(str::to_owned).or_else(|| source_file_name(path));
    let name = |fallback: &str| {
        bin_name.map_or_else(
            || path.file_stem().map_or_else(|| fallback.to_owned(), |stem| stem.to_string_lossy().into_owned()),
            str::to_owned,
        )
    };
    // A video stays where it is (they can be large) and is named by its whole path; its still
    // gives its shape.
    if crate::media::is_video(path) {
        let still = crate::media::load_picture(path)?;
        let file = path.to_string_lossy().into_owned();
        return Ok(Imported { file, name: name("Video"), file_name, width: still.width(), height: still.height() });
    }
    let (width, height) = measure(path)?;
    let dir = folder().ok_or_else(|| {
        t("notices.images.no_place", "Could not find where to keep pictures on this computer.").to_owned()
    })?;
    if bin_name.is_some()
        && let Some(file) = kept_picture(path, &dir)
    {
        return Ok(Imported { file, name: name("Picture"), file_name, width, height });
    }
    std::fs::create_dir_all(&dir).map_err(|e| {
        tf("notices.images.no_folder", "Could not make the Images folder: {error}", &[("error", &e.to_string())])
    })?;
    let ending = path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
    let file = format!("{}{ending}", sp_model::Uuid::new_v4());
    copy_into(path, &dir, &file)?;
    Ok(Imported { file, name: name("Picture"), file_name, width, height })
}

pub(crate) fn source_file_name(path: &Path) -> Option<String> {
    path.file_name().map(|name| name.to_string_lossy().into_owned())
}

/// How big a picture is, in pixels, the way up the camera held it. A picture in a format only
/// the system reads (HEIC, TIFF...) is measured by the system. Only the file's start is read.
pub fn measure(path: &Path) -> Result<(u32, u32), String> {
    let shown = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    crate::media::picture_size(path).map_err(|e| {
        tf(
            "notices.images.not_picture",
            "{name}: not a picture SoftPresenter can open ({error}).",
            &[("name", &shown), ("error", &e.to_string())],
        )
    })
}

/// Copies a picture into a folder under a name.
pub fn copy_into(path: &Path, folder: &Path, file: &str) -> Result<(), String> {
    let shown = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    // Copied under another name and then renamed, so a quit part way never leaves a picture that
    // is there but cut short.
    let writing = folder.join(format!("{file}.tmp"));
    std::fs::copy(path, &writing).and_then(|_| std::fs::rename(&writing, folder.join(file))).map_err(|e| {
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

    /// A video of the bin goes on the slide by its still: its file, which isn't even there, is
    /// never opened, so the window waits for no FFmpeg.
    #[test]
    fn a_bin_video_goes_on_the_slide_without_its_file_being_read() {
        let path = PathBuf::from("/nowhere/Waves.mp4");
        let item = sp_model::MediaItem::new("Waves".to_owned(), path.clone());
        let still = sp_render::Picture::from_rgba(64, 36, vec![255; 64 * 36 * 4]).unwrap();
        let video = for_the_editor(&item, Some(&still), false, || None).expect("nothing of it is read");
        assert_eq!((video.file.as_str(), video.name.as_str()), (path.to_str().unwrap(), "Waves"));
        assert_eq!((video.width, video.height, video.file_name.as_deref()), (64, 36, Some("Waves")));
        // One that plays though no still of it can be read has the shape of most.
        let plays = for_the_editor(&item, None, true, || None).expect("it can be shown");
        assert_eq!((plays.width, plays.height), (1920, 1080));
        // With no still yet there is no shape to give it: said, with why when that is known.
        let known = for_the_editor(&item, None, true, || Some("Waves can't be read.".to_owned()));
        assert_eq!(known.unwrap_err(), "Waves can't be read.");
        assert!(for_the_editor(&item, None, false, || None).unwrap_err().starts_with("Waves: "));
    }

    #[test]
    fn imports_keep_source_and_bin_names_separate_from_storage() {
        let dir = std::env::temp_dir().join(format!("sp-image-name-{}", sp_model::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Sunday Morning.png");
        image::RgbImage::from_pixel(16, 9, image::Rgb([10, 20, 30])).save(&path).unwrap();
        for (bin_name, expected) in [(None, "Sunday Morning.png"), (Some("Welcome screen"), "Welcome screen")] {
            let imported = import_into(&path, bin_name, || Some(dir.join("Images"))).unwrap();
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

    /// A picture sent from a page goes with its item in the bin, so one put on a slide from there
    /// is a copy of the slide's own; any other picture in the library's Media folder is named
    /// where it is.
    #[test]
    fn a_picture_sent_from_a_page_is_copied_for_a_slide() {
        let dir = std::env::temp_dir().join(format!("sp-image-sent-{}", sp_model::Uuid::new_v4()));
        let sent = dir.join("Media").join(crate::media::UPLOADS).join("Sky.png");
        let kept = dir.join("Media").join("Sea.png");
        std::fs::create_dir_all(sent.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(16, 9, image::Rgb([10, 20, 30])).save(&sent).unwrap();
        image::RgbImage::from_pixel(16, 9, image::Rgb([30, 20, 10])).save(&kept).unwrap();
        let placed = |path: &Path| import_into(path, Some("Sky"), || Some(dir.join("Images"))).unwrap().file;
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
        let items = [item("first.png"), clip.clone(), item("broken.png"), item("second.jpg")];
        let read = std::cell::RefCell::new(Vec::new());
        let (slides, problems) = dropped_media_slides(&items, |item| {
            assert!(!crate::media::is_video(&item.path), "a video is never read: {}", item.name);
            read.borrow_mut().push(item.name.clone());
            match item.name.as_str() {
                "broken.png" => Err("broken.png: not a picture SoftPresenter can open.".to_owned()),
                name => Ok(Imported {
                    file: format!("kept-{name}"),
                    name: name.to_owned(),
                    file_name: Some(name.to_owned()),
                    width: 16,
                    height: 9,
                }),
            }
        });
        assert_eq!(read.into_inner(), ["first.png", "broken.png", "second.jpg"]);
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
        let (slides, problems) = dropped_media_slides(&items[2..3], |_| Err("no".to_owned()));
        assert_eq!((slides.len(), problems.len()), (0, 1));
    }

    #[test]
    fn bin_pictures_reuse_files_already_kept_in_the_library() {
        let dir = std::env::temp_dir().join(format!("sp-bin-picture-{}", sp_model::Uuid::new_v4()));
        let images = dir.join("Images");
        let media = dir.join("Media");
        std::fs::create_dir_all(&media).unwrap();
        let path = dir.join("picture.png");
        image::RgbImage::from_pixel(16, 9, image::Rgb([10, 20, 30])).save(&path).unwrap();
        let import = |path: &Path| import_into(path, Some("Picture in the bin"), || Some(images.clone())).unwrap();
        let first = import(&path);
        assert_eq!(import(&path), first);
        assert_eq!(import(&images.join(&first.file)), first);
        let managed = media.join("picture.png");
        std::fs::copy(&path, &managed).unwrap();
        assert_eq!(import(&managed).file, "Media/picture.png");
        assert_eq!(std::fs::read_dir(images).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_whole_path_is_kept_and_a_name_is_looked_for_in_the_images_folder() {
        // A whole path as each system writes one.
        let whole = if cfg!(windows) { r"C:\pictures\logo.png" } else { "/pictures/logo.png" };
        assert_eq!(resolve(whole), Some(PathBuf::from(whole)));
        if let Some(found) = resolve("abc.png") {
            assert!(found.ends_with("Images/abc.png"), "{found:?}");
        }
        assert!(import(Path::new("/nowhere/none.png")).unwrap_err().starts_with("none.png:"));
    }
}
