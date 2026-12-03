//! Pictures placed on slides. A chosen picture is copied into the app's Images folder, so a
//! song keeps its pictures when the original file is moved or deleted.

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

/// Reads the picture a picture object names, for the renderer, as large as the screens need.
pub fn load(file: &str) -> Option<sp_render::Picture> {
    resolve(file).and_then(|path| crate::media::load_picture(&path).ok())
}

/// Reads the picture a picture object names no larger than `max_side` on its longer side, for
/// the renderer's small copies (thumbnails): decoded at that size, never whole.
pub fn load_at(file: &str, max_side: u32) -> Option<sp_render::Picture> {
    resolve(file).and_then(|path| crate::media::load_picture_at(&path, max_side).ok())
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

/// Copies a picture into the Images folder under a name of its own. The error is a sentence for
/// the operator.
pub fn import(path: &Path) -> Result<Imported, String> {
    import_into(path, None, folder)
}

/// Brings in a bin item under the name the operator sees in the bin.
pub fn import_from_bin(item: &sp_model::MediaItem) -> Result<Imported, String> {
    import_into(&item.path, Some(&item.name), folder)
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
/// the system reads (HEIC, TIFF...) is measured by decoding a copy of it.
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
