//! Data only: presentations, slides, text boxes, groups and themes, plus the plain-text song
//! parser. No drawing, no windows.

mod action;
pub mod bounded_zip;
mod build;
pub mod carried;
mod chorus_after;
mod columns;
mod format;
mod gradient;
mod html_references;
mod import;
mod json_project;
mod json_show;
mod last_row;
mod link;
pub mod mark_picture;
mod marked_set;
mod marked_song;
pub mod metafile;
mod names;
mod outline;
pub mod paragraphs;
mod pro_file;
mod reading;
mod reason;
mod reflow;
mod rtf;
mod section_song;
mod service_database;
mod softprojector;
mod song_database;
mod song_text;
mod spans;
pub mod sqlite_read;
mod sung_parts;
mod text_map;
mod theme;
mod tidy;
mod transition;
mod types;
pub mod values;
mod verse_database;
mod word_looks;

pub use action::{Announced, ClearWhat, ShowAction, TimerDo};
pub use build::{Build, BuildClock, BuildEffect, Moment, MomentPart, MovingParagraph, OneOnItsWay, on_its_way};
pub use chorus_after::{AS_SUNG, CHORUS_AFTER_EACH_VERSE, Part, part_of, sung_order};
pub use columns::Columns;
pub use format::{FORMAT_VERSION, from_json, from_library_json, library_json_fits, to_json, to_library_json};
pub use gradient::{GradientForm, GradientPath, GradientStop, GradientStops};
pub use html_references::decode_html_references;
pub use import::{
    MOST_LINES, SongTextMode, decode_text, import_song_text, section_name, share_out, without_chords,
    year_and_publisher,
};
pub use json_project::{begins_as_json_project, read_json_project};
pub use json_show::{begins_as_json_show, read_json_show};
pub use last_row::{LastRow, PictureSize, READABLE_ANGLE};
pub use link::{ClockFormat, ClockHours, FillLink, TextLink, TimerFormat, ValueLinks};
pub use mark_picture::MarkPicture;
pub use marked_set::read_marked_set;
pub use marked_song::{begins_as_marked_song, read_marked_song};
pub use names::{address_path, repair_garbled, zip_entry_name};
pub use outline::{LineCap, LineEnd, LineEndForm, LineJoin, LineLook, Outline, OutlinePath, OutlineStep, PathFill};
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub use pro_file::example as pro_example;
pub use pro_file::{
    LARGEST_PRO_FILE, ProBox, ProCheck, ProDocument, ProFolder, ProKind, ProLeftOut, ProListsOf, ProMedia,
    ProPlaylists, ProShows, ProSongKnown, ProSongsMatched, match_pro_songs, read_pro_document, read_pro_file,
    read_pro_playlists,
};
pub use reading::{PartNames, decode_unicode, decode_xml};
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub use reason::one_of_each as reasons_one_of_each;
pub use reason::{Damage, Reason};
pub use reflow::LeftOut;
pub use rtf::rtf_to_text;
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub use section_song::example as song_pack_example;
pub use section_song::read_song_pack;
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub use service_database::example as service_database_example;
pub use service_database::read_service_database;
pub use softprojector::{
    SongbookProblem, SongbookRead, SongbookSong, from_softprojector, read_songbook, read_songbook_whole,
};
/// Small songbooks made for tests (`tests/songbooks`), for other crates' tests.
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub mod songbook_examples {
    /// A whole database of several songbooks, 226 songs.
    pub const DATABASE: &[u8] = include_bytes!("../tests/songbooks/database.sqlite");
    /// One exported songbook, "Zpěvník pro zkoušku", 7 songs.
    pub const SONGBOOK: &[u8] = include_bytes!("../tests/songbooks/songbook.sps");
}
pub use paragraphs::{MOST_PARAGRAPHS, ParagraphStyle};
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub use song_database::example as song_database_example;
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub use song_database::older::example as older_song_database_example;
pub use song_database::{NoWords, older::read_older_song_database, read_song_database};
pub use song_text::{
    GROUP_KEYS, clean_box_text, group_color, group_name_in_english, groups_for_key, key_for_group, parse_song_text,
    same_part, to_song_text,
};
pub use spans::{
    Drawn, DrawnMap, MOST_SPANS, SpanMix, SpanStyle, TextSpan, byte_ranges, clear_in_spans, edit_text, look_of_range,
    restyle, restyle_range, smallest_edit, style_at,
};
pub use theme::{
    Align, BIBLE_TEMPLATE, BIBLE_THEME_ID, BUILTIN_TEMPLATES, BUILTIN_THEME, BoxStyle, Caps, DEFAULT_FONT_FAMILY,
    EndLook, EndMark, EndPlace, EndUnder, Gradient, GradientKind, LINE_HEIGHT, LineFill, LineTransform, ListStyle,
    Scaling, Scroll, Shadow, SlideRect, TextStyle, Theme, ThemeTemplate, ThemeVersion, VAlign, Version, all_versions,
    fonts_used, missing_fonts,
};
pub use tidy::{
    CharFixes, LeftWhole, MOST_TIDY_LINES, Split, SplitWhy, Tidied, TidyOptions, TitleFix, WholeWhy, first_line,
    tidy_song, tidy_text, tidy_title, words_key,
};
pub use transition::{Direction, Transition, TransitionKind};
pub use types::{
    AIRPLAY_SOURCE, Arrangement, CaptureInput, CatalogOrigin, Copyright, Cut, Group, ImageFit, ImageMask, InputKind,
    Keep, MOST_TIMES, MediaItem, NdiMedia, NdiQuality, Object, ObjectKind, Pass, Placing, Presentation, Rgba, Role,
    Run, Shape, Slide, StageShows, StageWords, StrokeLook, Sung, VideoEnd, VideoSettings, capture_input,
    capture_source, input_kind, ndi_computer, ndi_short_name,
};
pub use uuid::Uuid;
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub use verse_database::example as verse_database_example;
pub use verse_database::{is_verse_database, read_verse_database, rows_left_behind};
pub use word_looks::{Capitals, RAISED_SIZE};

/// Slides are authored at this size and scaled to the screen.
pub const SLIDE_WIDTH: f32 = 1920.0;
/// See [`SLIDE_WIDTH`].
pub const SLIDE_HEIGHT: f32 = 1080.0;
/// The whole slide, edge to edge.
pub const WHOLE_SLIDE: SlideRect = SlideRect { x: 0.0, y: 0.0, w: SLIDE_WIDTH, h: SLIDE_HEIGHT };

pub use values::{DataList, Datum, LiveValue, NumberFormat, PictureRef, ValueKind, ValueReading, WhenStale};
