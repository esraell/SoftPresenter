//! Where a picture a value names comes from: a web address, or a picture in the library's
//! Images folder by its name there.

use serde::{Deserialize, Serialize};

/// A picture named by a value (a testimonial's photo, say): fetched from a web address, or
/// read from the library's Images folder by its file name there. Written in a file as
/// `{"url": "https://…"}` or `{"library": "name.png"}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PictureRef {
    /// An `http` or `https` address.
    Url(String),
    /// A file name in the Images folder.
    Library(String),
}

impl PictureRef {
    /// Reads a picture from a value's words: one starting with `http://` or `https://` (in any
    /// case) is a web address, anything else a name in the library. Spaces around it are
    /// dropped; nothing at all names no picture.
    pub fn from_text(text: &str) -> Option<PictureRef> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let lower = text.get(..8).unwrap_or(text).to_ascii_lowercase();
        Some(if lower.starts_with("http://") || lower.starts_with("https://") {
            PictureRef::Url(text.to_owned())
        } else {
            PictureRef::Library(text.to_owned())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_name_a_web_address_or_a_library_picture() {
        assert_eq!(
            PictureRef::from_text(" https://example.org/a.jpg "),
            Some(PictureRef::Url("https://example.org/a.jpg".into()))
        );
        assert_eq!(
            PictureRef::from_text("HTTP://example.org/a.png"),
            Some(PictureRef::Url("HTTP://example.org/a.png".into()))
        );
        assert_eq!(PictureRef::from_text("face.png"), Some(PictureRef::Library("face.png".into())));
        assert_eq!(
            PictureRef::from_text("ftp://example.org/a.png"),
            Some(PictureRef::Library("ftp://example.org/a.png".into()))
        );
        assert_eq!(PictureRef::from_text("  "), None);
        assert_eq!(PictureRef::from_text("пример"), Some(PictureRef::Library("пример".into())));
    }

    #[test]
    fn a_picture_is_written_by_where_it_comes_from() {
        let url = PictureRef::Url("https://example.org/a.jpg".into());
        assert_eq!(serde_json::to_string(&url).unwrap(), r#"{"url":"https://example.org/a.jpg"}"#);
        let library: PictureRef = serde_json::from_str(r#"{"library":"face.png"}"#).unwrap();
        assert_eq!(library, PictureRef::Library("face.png".into()));
    }
}
