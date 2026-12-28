//! The picture description shared by the main and a room's follower (PROTOCOL.md, slice 1): the
//! messages on `/api/room`, a frame and the overlay in a form that travels, and the theme
//! documents they name by their SHA-256.
//!
//! - **Nothing the box reads is named by the main.** Slice 1 sends no pictures, so the main empties
//!   every picture's file, web page's address and the theme's background picture before sending
//!   ([`FrameWire::from_frame`], [`ThemeDocs`]), and the box empties them again as each message is
//!   read ([`RoomMsg::parse`], [`Docs::insert`]): the box's picture loader takes whole paths
//!   (`images::resolve`), so a name off the wire never reaches it.
//! - **Documents by hash.** A theme travels once per connection as a `doc`, named by the SHA-256
//!   of its JSON exactly as sent; the box checks the hash, keeps a few, and a state names its theme
//!   by that hash. A state whose theme hasn't come is drawn in the built-in theme, and the hash is
//!   listed as missing, never refused.
//! - **Limits.** A text message is at most 1 MiB, a slide at most [`MOST_OBJECTS_PER_SLIDE`]
//!   objects, the props at most [`MOST_PROPS`] slides, and JSON nests as deep as serde_json's
//!   default allows. An object of a kind this copy doesn't know is skipped and counted.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sp_model::{ImageFit, Object, ObjectKind, Slide, Theme, Transition, Uuid};
use sp_render::{MIRROR_SOURCE, is_web_key};

use crate::{
    messages,
    output::{Frame, Overlay},
    props::TestPattern,
    stage::About,
    timers::Timer,
};

/// The room protocol's version: a box refuses a main whose version differs (close 4426).
pub const PROTOCOL: u32 = 1;
pub const MOST_TEXT_BYTES: usize = 1 << 20;
pub const MOST_OBJECTS_PER_SLIDE: usize = 2000;
/// The most props a state carries.
pub const MOST_PROPS: usize = 64;
/// The most theme documents a box keeps at once: those the state applied names, and the newest
/// others up to this many.
pub const MOST_DOCS: usize = 16;

#[allow(clippy::large_enum_variant)] // Keep State inline with the other message payloads.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum RoomMsg {
    Hello {
        protocol: u32,
        model: u32,
        app: String,
        main_id: Uuid,
        main_name: String,
        epoch: String,
    },
    Welcome {
        protocol: u32,
        model: u32,
        app: String,
        box_id: Uuid,
        room: String,
        painter: PainterInfo,
        applied: Option<Applied>,
    },
    Refused {
        why: String,
    },
    Doc {
        hash: String,
        kind: DocKind,
        json: String,
    },
    State(RoomState),
    Status {
        applied: Option<Applied>,
        shown_seq: Option<u64>,
        state_hash: Option<String>,
        unknown_objects: u32,
        /// Skipped objects carrying a build in or build out, counted once per object.
        #[serde(default)]
        unknown_objects_with_builds: u32,
        left_out: Vec<String>,
        /// Theme documents a state named that the box doesn't have (it drew the built-in theme).
        #[serde(default)]
        missing: Vec<String>,
    },
    /// Main → box: the main is detached at its end (`sp room detach`); the box forgets it.
    Detach,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PainterInfo {
    pub kind: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub epoch: String,
    pub seq: u64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocKind {
    Theme,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomState {
    pub epoch: String,
    pub seq: u64,
    pub main_ms: u64,
    pub frame: FrameWire,
    pub overlay: OverlayWire,
    pub docs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameWire {
    pub slide: Option<Slide>,
    pub next: Option<Slide>,
    pub theme: String,
    pub version: Option<Uuid>,
    pub enabled: bool,
    pub transition: Transition,
    pub media_transition: Transition,
    pub usual: Transition,
    pub about: About,
    pub build_step: usize,
    /// (New in 1.2.0: a computer before it doesn't say.)
    #[serde(default)]
    pub build_finished: bool,
    pub words_hidden: bool,
    pub end_mark: Option<f32>,
    pub voxlive: bool,
    pub media_fit: ImageFit,
    pub left_out: Vec<LeftOut>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOut {
    Media,
    SlideVideo,
    NdiMedia,
    Ndi(String),
    Web,
    Mirror,
    /// A picture on the slide, the next slide, a prop or in the theme: slice 1 sends none.
    Pictures,
}

impl LeftOut {
    /// As the box's status lists it: `web`, `ndi:CAM 1 (Main)`.
    pub fn word(&self) -> String {
        match self {
            LeftOut::Media => "media".to_owned(),
            LeftOut::SlideVideo => "slide_video".to_owned(),
            LeftOut::NdiMedia => "ndi_media".to_owned(),
            LeftOut::Ndi(source) => format!("ndi:{source}"),
            LeftOut::Web => "web".to_owned(),
            LeftOut::Mirror => "mirror".to_owned(),
            LeftOut::Pictures => "pictures".to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverlayWire {
    pub message: Option<(String, messages::Look)>,
    pub stage_message: Option<String>,
    /// Timer settings travel with the overlay. Timer's serde skips its run state, so in slice 1
    /// a running timer shows on the box as stopped (PROTOCOL.md 8.1 step 1).
    pub timers: Vec<Timer>,
    pub clock_12: bool,
    pub props: Vec<Slide>,
    pub copyright: Option<String>,
    pub test_pattern: Option<TestPattern>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkippedObjects {
    pub objects: u32,
    pub with_builds: u32,
    /// Picture files, web page addresses and NDI source names emptied as they were read.
    pub names: u32,
}

impl RoomMsg {
    /// Reads one message and counts the unrecognised objects skipped across its inline slides,
    /// emptying every name in them the box would otherwise read ([`neutralise_slide`]). Theme
    /// document counts are returned by `Docs::insert`.
    pub fn parse(text: &str) -> Result<(RoomMsg, SkippedObjects), String> {
        if text.len() > MOST_TEXT_BYTES {
            return Err(format!("Room message exceeds {MOST_TEXT_BYTES} bytes"));
        }
        // Keep serde_json's default nesting limit, including inside objects we might skip.
        let mut message: Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
        let mut skipped = SkippedObjects::default();
        if message.get("t").and_then(Value::as_str) == Some("state") {
            for path in ["/frame/slide", "/frame/next"] {
                if let Some(slide) = message.pointer_mut(path) {
                    read_slide_objects(slide, &mut skipped)?;
                }
            }
            if let Some(props) = message.pointer_mut("/overlay/props").and_then(Value::as_array_mut) {
                if props.len() > MOST_PROPS {
                    return Err(format!("Room state exceeds {MOST_PROPS} props"));
                }
                for slide in props {
                    read_slide_objects(slide, &mut skipped)?;
                }
            }
        }
        let mut message: RoomMsg = serde_json::from_value(message).map_err(|err| err.to_string())?;
        if let RoomMsg::State(state) = &mut message {
            let slides = state.frame.slide.iter_mut().chain(&mut state.frame.next).chain(&mut state.overlay.props);
            for slide in slides {
                skipped.names += neutralise_slide(slide);
            }
        }
        Ok((message, skipped))
    }
}

fn read_slide_objects(slide: &mut Value, skipped: &mut SkippedObjects) -> Result<(), String> {
    if let Some(objects) = slide.get_mut("objects").and_then(Value::as_array_mut) {
        if objects.len() > MOST_OBJECTS_PER_SLIDE {
            return Err(format!("Room slide exceeds {MOST_OBJECTS_PER_SLIDE} objects"));
        }
        skip_unknown_objects(objects, skipped);
    }
    Ok(())
}

fn skip_unknown_objects(objects: &mut Vec<Value>, skipped: &mut SkippedObjects) {
    objects.retain(|object| match object.get("kind").and_then(Value::as_str) {
        Some(kind) if !matches!(kind, "text" | "shape" | "image" | "web" | "ndi" | "mirror" | "screen") => {
            skipped.objects += 1;
            // Removing a click build shifts later steps on the follower. The transmitted
            // build_step still comes from the original slide. Count affected objects for Status.
            let has = |field| object.get(field).is_some_and(|build| !build.is_null());
            if ["build_in", "build_out", "moments"].into_iter().any(has) {
                skipped.with_builds += 1;
            }
            false
        }
        _ => true,
    });
}

/// Empties every name a slide from the wire carries that the box would read or reach: each
/// picture's file (the box's picture loader takes whole paths and climbs nowhere else only for
/// relative names, `images::resolve`), each web page's address and each NDI source's name. Slice 1
/// keeps no assets, so no file name is kept, not even an `asset:` one; slice 2 keeps only
/// `asset:<64 hex>` names, looked up in the box's cache. How many were emptied.
pub fn neutralise_slide(slide: &mut Slide) -> u32 {
    neutralise_objects(&mut slide.objects)
}

/// The same for a theme: its background picture and every template's objects.
pub fn neutralise_theme(theme: &mut Theme) -> u32 {
    let mut emptied = u32::from(theme.background_picture.take().is_some());
    for template in theme.all_templates_mut() {
        emptied += neutralise_objects(&mut template.objects);
    }
    emptied
}

fn neutralise_objects(objects: &mut [Object]) -> u32 {
    let mut emptied = 0;
    for object in objects {
        let name = match &mut object.kind {
            ObjectKind::Image { file, .. } => file,
            ObjectKind::Web { url } => url,
            ObjectKind::Ndi { source, .. } => source,
            _ => continue,
        };
        if !name.is_empty() {
            name.clear();
            emptied += 1;
        }
    }
    emptied
}

/// A slide as the main sends it: picture files and web page addresses emptied (no picture
/// travels in slice 1, and a page's address may be a paid captions link), NDI names kept for the
/// box's status. Whether a picture was emptied.
fn slide_to_send(slide: &Slide) -> (Slide, bool) {
    let mut sent = slide.clone();
    let mut pictures = false;
    for object in &mut sent.objects {
        match &mut object.kind {
            ObjectKind::Image { file, .. } if !file.is_empty() => {
                file.clear();
                pictures = true;
            }
            ObjectKind::Web { url } => url.clear(),
            _ => {}
        }
    }
    (sent, pictures)
}

/// Theme documents a follower holds, by hash, newest last.
#[derive(Default)]
pub struct Docs {
    themes: HashMap<String, ThemeDoc>,
    order: Vec<String>,
}

struct ThemeDoc {
    theme: Arc<Theme>,
    skipped: SkippedObjects,
}

impl Docs {
    /// Stores a document, once its JSON is checked against its hash, and returns its skipped-object
    /// counts (including on repeat receipt). Past [`MOST_DOCS`], the oldest not in `keep` (the
    /// state applied) is let go; with all of them in `keep`, the document is refused.
    #[cfg(test)]
    pub fn insert(&mut self, hash: String, kind: DocKind, json: &str) -> Result<SkippedObjects, String> {
        self.insert_keeping(hash, kind, json, &[])
    }

    pub fn insert_keeping(
        &mut self,
        hash: String,
        kind: DocKind,
        json: &str,
        keep: &[String],
    ) -> Result<SkippedObjects, String> {
        if doc_hash(json) != hash {
            return Err(format!("Room document does not match its hash {hash}"));
        }
        match kind {
            DocKind::Theme => {
                if let Some(doc) = self.themes.get(&hash) {
                    // Sent again, it is in use again: among the last to be let go.
                    self.order.retain(|held| *held != hash);
                    self.order.push(hash);
                    return Ok(doc.skipped);
                }
                let doc = read_theme(json).map_err(|err| format!("Room theme {hash}: {err}"))?;
                while self.themes.len() >= MOST_DOCS {
                    let Some(at) = self.order.iter().position(|old| !keep.contains(old)) else {
                        return Err(format!("Room box holds {MOST_DOCS} documents the state needs"));
                    };
                    let old = self.order.remove(at);
                    self.themes.remove(&old);
                }
                let skipped = doc.skipped;
                self.order.push(hash.clone());
                self.themes.insert(hash, doc);
                Ok(skipped)
            }
        }
    }

    /// Whether a document is held.
    pub fn has(&self, hash: &str) -> bool {
        self.themes.contains_key(hash)
    }

    /// How many documents are held.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.themes.len()
    }
}

fn read_theme(json: &str) -> Result<ThemeDoc, String> {
    let mut file: Value = serde_json::from_str(json).map_err(|err| err.to_string())?;
    let mut skipped = SkippedObjects::default();
    if let Some(theme) = file.get_mut("theme") {
        read_templates(theme, &mut skipped);
        if let Some(versions) = theme.get_mut("versions").and_then(Value::as_array_mut) {
            for version in versions {
                read_templates(version, &mut skipped);
            }
        }
    }
    // Keep the model's file format and version checks, as well as its theme migrations.
    let mut theme = Theme::from_json(&file.to_string())?;
    skipped.names += neutralise_theme(&mut theme);
    Ok(ThemeDoc { theme: Arc::new(theme), skipped })
}

fn read_templates(set: &mut Value, skipped: &mut SkippedObjects) {
    if let Some(templates) = set.get_mut("templates").and_then(Value::as_array_mut) {
        for template in templates {
            if let Some(objects) = template.get_mut("objects").and_then(Value::as_array_mut) {
                skip_unknown_objects(objects, skipped);
            }
        }
    }
}

/// A theme document as the main sends it: its hash and its JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub hash: String,
    pub json: Arc<str>,
}

impl Doc {
    /// The `doc` message that carries it.
    pub fn message(&self) -> RoomMsg {
        RoomMsg::Doc { hash: self.hash.clone(), kind: DocKind::Theme, json: self.json.to_string() }
    }
}

/// The main's theme documents: the last theme's JSON and hash, kept while the frames name the
/// same theme, so a slide change on the main thread costs no theme JSON or hashing. Which
/// documents a connection has sent is the link's to know (`room::link`), so a reconnect sends
/// them again.
#[derive(Default)]
pub struct ThemeDocs {
    last: Option<(Arc<Theme>, Doc)>,
}

impl ThemeDocs {
    /// The document for `theme`, its background picture and template pictures emptied.
    pub fn doc(&mut self, theme: &Arc<Theme>) -> Doc {
        if let Some((kept, doc)) = &self.last
            && Arc::ptr_eq(kept, theme)
        {
            return doc.clone();
        }
        let mut sent = (**theme).clone();
        neutralise_theme(&mut sent);
        let json = sent.to_json();
        let doc = Doc { hash: doc_hash(&json), json: json.into() };
        self.last = Some((theme.clone(), doc.clone()));
        doc
    }
}

/// The SHA-256 of a text, in small hex: a document's name, and a state's hash.
pub fn doc_hash(json: &str) -> String {
    format!("{:x}", Sha256::digest(json.as_bytes()))
}

impl FrameWire {
    /// A frame as the main sends it, with its theme's document.
    pub fn from_frame(frame: &Frame, docs: &mut ThemeDocs) -> (FrameWire, Doc) {
        let mut left_out = Vec::new();
        if frame.media.is_some() || frame.video.is_some() {
            left_out.push(LeftOut::Media);
        }
        if frame.slide_video.iter().any(|(name, _)| !is_web_key(name)) {
            left_out.push(LeftOut::SlideVideo);
        }
        if frame.ndi_media.is_some() {
            left_out.push(LeftOut::NdiMedia);
        }
        let mut add = |source| {
            if !left_out.contains(&source) {
                left_out.push(source);
            }
        };
        for source in frame.ndi.iter().filter(|source| source.as_str() != MIRROR_SOURCE) {
            add(LeftOut::Ndi(source.clone()));
        }
        if let Some(slide) = &frame.slide {
            let layout = crate::layout_behind(slide, &frame.theme, frame.version);
            let objects = slide.objects.iter().chain(layout.iter().flat_map(|layout| &layout.objects));
            for object in objects.filter(|object| !object.hidden) {
                match &object.kind {
                    ObjectKind::Ndi { source, .. } if !source.is_empty() && source != MIRROR_SOURCE => {
                        add(LeftOut::Ndi(source.clone()));
                    }
                    ObjectKind::Web { url } if sp_video::web::allowed(url) => add(LeftOut::Web),
                    ObjectKind::Mirror { .. } => add(LeftOut::Mirror),
                    _ => {}
                }
            }
        }
        let slide = frame.slide.as_deref().map(slide_to_send);
        let next = frame.next.as_deref().map(slide_to_send);
        let theme_pictures = frame.theme.background_picture.is_some()
            || frame.theme.all_templates().any(|template| {
                template
                    .objects
                    .iter()
                    .any(|object| matches!(&object.kind, ObjectKind::Image { file, .. } if !file.is_empty()))
            });
        if theme_pictures || slide.iter().chain(&next).any(|(_, pictures)| *pictures) {
            add(LeftOut::Pictures);
        }
        let doc = docs.doc(&frame.theme);
        let wire = FrameWire {
            slide: slide.map(|(slide, _)| slide),
            next: next.map(|(slide, _)| slide),
            theme: doc.hash.clone(),
            version: frame.version,
            enabled: frame.enabled,
            transition: frame.transition,
            media_transition: frame.media_transition,
            usual: frame.usual,
            about: frame.about.clone(),
            build_step: frame.build_step,
            build_finished: frame.build_finished,
            words_hidden: frame.words_hidden,
            end_mark: frame.end_mark,
            voxlive: frame.voxlive,
            media_fit: frame.media_fit,
            left_out,
        };
        (wire, doc)
    }

    /// The frame the box's screens are given. A theme document that hasn't come is drawn as the
    /// built-in theme, and its hash comes back as missing: the state is applied all the same.
    pub fn to_frame(&self, docs: &Docs) -> (Frame, Option<String>) {
        let (theme, missing) = match docs.themes.get(&self.theme) {
            Some(doc) => (doc.theme.clone(), None),
            None => (Arc::new(Theme::builtin()), Some(self.theme.clone())),
        };
        let frame = Frame {
            media: None,
            video: None,
            slide_video: Vec::new(),
            ndi_media: None,
            ndi: Vec::new(),
            slide: self.slide.clone().map(Arc::new),
            next: self.next.clone().map(Arc::new),
            theme,
            version: self.version,
            enabled: self.enabled,
            transition: self.transition,
            media_transition: self.media_transition,
            usual: self.usual,
            about: self.about.clone(),
            build_step: self.build_step,
            build_finished: self.build_finished,
            words_hidden: self.words_hidden,
            end_mark: self.end_mark,
            voxlive: self.voxlive,
            media_fit: self.media_fit,
        };
        (frame, missing)
    }
}

impl OverlayWire {
    /// The overlay as the main sends it: the props' pictures emptied, as a slide's are.
    pub fn from_overlay(overlay: &Overlay) -> OverlayWire {
        OverlayWire {
            message: overlay.message.clone(),
            stage_message: overlay.stage_message.clone(),
            timers: overlay.timers.clone(),
            clock_12: overlay.clock_12,
            props: overlay.props.iter().map(|prop| slide_to_send(prop).0).collect(),
            copyright: overlay.copyright.clone(),
            test_pattern: overlay.test_pattern,
        }
    }

    pub fn into_overlay(self) -> Overlay {
        Overlay {
            message: self.message,
            stage_message: self.stage_message,
            timers: self.timers,
            clock_12: self.clock_12,
            props: self.props,
            copyright: self.copyright,
            test_pattern: self.test_pattern,
            // The box's own live values: the screens keep theirs through an overlay.
            live_values: Default::default(),
        }
    }
}

// The file names of a slide and a theme, for slice 2 to turn into asset names (PROTOCOL.md 8.2);
// slice 1 sends none (`neutralise_slide`).

/// Visit the file paths of pictures and video boxes on a slide.
#[cfg_attr(not(test), expect(dead_code, reason = "slice 2 sends pictures by asset name"))]
pub fn rewrite_files(slide: &mut Slide, f: impl FnMut(&mut String)) {
    rewrite_object_files(&mut slide.objects, f);
}

/// Visit the background and the file paths in all of a theme's templates.
#[cfg_attr(not(test), expect(dead_code, reason = "slice 2 sends pictures by asset name"))]
pub fn rewrite_theme_files(theme: &mut Theme, mut f: impl FnMut(&mut String)) {
    if let Some(background) = &mut theme.background_picture {
        f(background);
    }
    for template in theme.all_templates_mut() {
        rewrite_object_files(&mut template.objects, &mut f);
    }
}

#[cfg_attr(not(test), expect(dead_code, reason = "slice 2 sends pictures by asset name"))]
fn rewrite_object_files(objects: &mut [Object], mut f: impl FnMut(&mut String)) {
    for object in objects {
        if let ObjectKind::Image { file, .. } = &mut object.kind {
            f(file);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sp_model::{Build, BuildClock, BuildEffect, Outline, OutlinePath, OutlineStep, PathFill};
    use sp_model::{Rgba, Role, Shape, ThemeVersion, TransitionKind};
    use sp_render::{Fonts, Layers, Picture, ProcessorPainter};

    pub(crate) fn song_slide(words: &str) -> Slide {
        Slide::new(vec![Object::text(Role::primary(), words)])
    }

    pub(crate) fn frame() -> Frame {
        let mut theme = Theme::builtin();
        theme.name = "Evening songs".to_owned();
        theme.background = Some(Rgba::rgb(18, 34, 58));
        let version = Uuid::from_u128(7);
        let mut templates = theme.templates.clone();
        for template in templates.iter_mut().filter(|template| template.songs) {
            template.boxes[0].fill = Rgba::rgb(255, 220, 140);
        }
        theme.versions.push(ThemeVersion { id: version, name: "Evening".to_owned(), templates });
        Frame {
            media: None,
            video: None,
            slide_video: Vec::new(),
            ndi_media: None,
            ndi: Vec::new(),
            slide: Some(Arc::new(song_slide("Light across the windows"))),
            next: Some(Arc::new(song_slide("Evening settles on the hill"))),
            theme: Arc::new(theme),
            version: Some(version),
            enabled: true,
            transition: Transition::of(TransitionKind::Wipe),
            media_transition: Transition::of(TransitionKind::Fade),
            usual: Transition::of(TransitionKind::Push),
            about: About { title: Some("Evening Song".to_owned()), group: Some("Verse 2".to_owned()) },
            build_step: 2,
            build_finished: true,
            words_hidden: true,
            end_mark: Some(1000.0),
            voxlive: true,
            media_fit: ImageFit::Stretch,
        }
    }

    fn state(frame: &Frame, overlay: &Overlay, docs: &mut ThemeDocs) -> (RoomMsg, Doc) {
        let (frame, doc) = FrameWire::from_frame(frame, docs);
        let state = RoomMsg::State(RoomState {
            epoch: "evening-service".to_owned(),
            seq: 23,
            main_ms: 1200,
            docs: vec![frame.theme.clone()],
            frame,
            overlay: OverlayWire::from_overlay(overlay),
        });
        (state, doc)
    }

    fn receive_docs(doc: &Doc) -> Docs {
        let mut docs = Docs::default();
        let text = serde_json::to_string(&doc.message()).unwrap();
        let (RoomMsg::Doc { hash, kind, json }, skipped) = RoomMsg::parse(&text).unwrap() else {
            panic!("expected a theme document");
        };
        assert_eq!(skipped, SkippedObjects::default());
        assert_eq!(hash, doc_hash(&json));
        assert!(docs.insert(hash.clone(), kind, "{}").is_err());
        assert_eq!(docs.insert(hash, kind, &json).unwrap(), SkippedObjects::default());
        docs
    }

    #[test]
    fn frame_and_overlay_round_trip() {
        let mut frame = frame();
        let mut tag = Object::shape(Shape::Arrow);
        let steps = vec![OutlineStep::Move([0.0, 0.0]), OutlineStep::Line([1.5, 0.5]), OutlineStep::Close];
        tag.outline = Outline::new(vec![OutlinePath { steps, fill: PathFill::Darker, line: true }]);
        assert!(tag.outline.is_some());
        Arc::make_mut(frame.slide.as_mut().unwrap()).objects.push(tag);
        let mut timer = Timer::new("Service starts".to_owned());
        let now = std::time::Instant::now();
        timer.start(now);
        let overlay = Overlay {
            message: Some(("Please take a seat".to_owned(), messages::Look::TopBand)),
            stage_message: Some("Go to verse two".to_owned()),
            timers: vec![timer],
            clock_12: true,
            props: vec![song_slide("Evening service")],
            copyright: Some("© Test song".to_owned()),
            test_pattern: Some(TestPattern::Grid),
            live_values: Default::default(),
        };

        let mut out = ThemeDocs::default();
        let (message, doc) = state(&frame, &overlay, &mut out);
        let docs = receive_docs(&doc);
        let text = serde_json::to_string(&message).unwrap();
        assert!(text.starts_with(r#"{"t":"state","epoch":"evening-service","#));
        let (RoomMsg::State(received), count) = RoomMsg::parse(&text).unwrap() else {
            panic!("expected a state");
        };
        assert_eq!(count, SkippedObjects::default());
        assert_eq!(received.epoch, "evening-service");
        assert_eq!(received.seq, 23);
        assert_eq!(received.main_ms, 1200);
        assert_eq!(received.docs, vec![received.frame.theme.clone()]);

        // A theme that hasn't come: the built-in one, and the hash said missing.
        let (fallback, missing) = received.frame.to_frame(&Docs::default());
        assert_eq!(missing.as_ref(), Some(&received.frame.theme));
        assert_eq!(*fallback.theme, Theme::builtin());
        assert_eq!(fallback.slide, frame.slide);
        let (rebuilt, missing) = received.frame.to_frame(&docs);
        assert_eq!(missing, None);
        assert_eq!(rebuilt.slide, frame.slide);
        assert_eq!(rebuilt.next, frame.next);
        assert_eq!(rebuilt.theme, frame.theme);
        assert_eq!(rebuilt.version, frame.version);
        assert_eq!(rebuilt.enabled, frame.enabled);
        assert_eq!(rebuilt.transition, frame.transition);
        assert_eq!(rebuilt.media_transition, frame.media_transition);
        assert_eq!(rebuilt.usual, frame.usual);
        assert_eq!(rebuilt.about, frame.about);
        assert_eq!((rebuilt.build_step, rebuilt.build_finished), (frame.build_step, frame.build_finished));
        assert_eq!(rebuilt.words_hidden, frame.words_hidden);
        assert_eq!(rebuilt.end_mark, frame.end_mark);
        assert_eq!(rebuilt.voxlive, frame.voxlive);
        assert_eq!(rebuilt.media_fit, frame.media_fit);
        assert!(received.frame.left_out.is_empty());

        let mut restored_overlay = received.overlay.into_overlay();
        // Slice 1 sends a timer's settings, not its running time: on the main it has run on five
        // seconds later; on the box it shows what a stopped timer shows, then as now.
        let later = now + std::time::Duration::from_secs(5);
        assert_ne!(overlay.timers[0].value(later, 0), overlay.timers[0].value(now, 0), "the main's timer runs");
        assert_eq!(restored_overlay.timers[0].value(later, 0), restored_overlay.timers[0].value(now, 0));
        // (Both set back: that somebody set one back isn't sent either, and only the main asks it, of a
        // timer that counts by itself on its days.)
        let mut expected = overlay;
        expected.timers[0].reset(0);
        restored_overlay.timers[0].reset(0);
        assert_eq!(restored_overlay, expected);

        // The same theme, read back, makes the same document; the same Arc isn't made again.
        assert_eq!(FrameWire::from_frame(&rebuilt, &mut ThemeDocs::default()).0.theme, received.frame.theme);
        assert!(Arc::ptr_eq(&out.doc(&frame.theme).json, &doc.json));
    }

    #[test]
    fn left_out_reports_unavailable_sources() {
        let mut frame = frame();
        frame.slide = Some(Arc::new(Slide::new(vec![
            Object::ndi("Camera (Wide)".to_owned()),
            Object::ndi("Camera (Side)".to_owned()),
            Object::web("https://example.com".to_owned()),
            Object::mirror(),
        ])));
        frame.media = Picture::from_rgba(1, 1, vec![200, 180, 160, 255]);
        assert!(frame.media.is_some());
        frame.ndi_media = Some("Camera (Lobby)".to_owned());
        frame.ndi = vec!["Camera (Wide)".to_owned()];
        let mut out = ThemeDocs::default();
        let (message, doc) = state(&frame, &Overlay::default(), &mut out);
        let docs = receive_docs(&doc);
        let (RoomMsg::State(received), skipped) = RoomMsg::parse(&serde_json::to_string(&message).unwrap()).unwrap()
        else {
            panic!("expected a state");
        };
        // The two cameras' names travel for the status, and are emptied as the box reads them.
        assert_eq!(skipped, SkippedObjects { names: 2, ..SkippedObjects::default() });
        assert_eq!(
            received.frame.left_out,
            vec![
                LeftOut::Media,
                LeftOut::NdiMedia,
                LeftOut::Ndi("Camera (Wide)".to_owned()),
                LeftOut::Ndi("Camera (Side)".to_owned()),
                LeftOut::Web,
                LeftOut::Mirror,
            ]
        );
        let (rebuilt, _) = received.frame.to_frame(&docs);
        assert!(rebuilt.media.is_none());
        assert!(rebuilt.video.is_none());
        assert!(rebuilt.slide_video.is_empty());
        assert!(rebuilt.ndi_media.is_none());
        assert!(rebuilt.ndi.is_empty());
        let mut expected = (**frame.slide.as_ref().unwrap()).clone();
        assert_eq!(neutralise_slide(&mut expected), 3, "two cameras and the page");
        assert_eq!(rebuilt.slide.as_deref(), Some(&expected));
    }

    #[test]
    fn left_out_uses_live_source_keys_and_shown_layout() {
        let web = || Object::web("https://example.org/clock".to_owned());
        let camera = || Object::ndi("Camera (Wide)".to_owned());
        let mut frame = frame();
        let version = &mut Arc::make_mut(&mut frame.theme).versions[0];
        version.templates.truncate(1);
        version.templates[0].id = Uuid::from_u128(74);
        version.templates[0].objects = vec![
            web(),
            web(),
            Object::mirror(),
            Object::mirror(),
            camera(),
            Object { hidden: true, ..Object::ndi("Camera (Hidden layout)".to_owned()) },
        ];
        frame.slide = Some(Arc::new(Slide::new(vec![
            Object::text(Role::primary(), "Welcome"),
            Object { hidden: true, ..web() },
            Object { hidden: true, ..Object::mirror() },
            Object { hidden: true, ..Object::ndi("Camera (Hidden)".to_owned()) },
            Object::ndi(String::new()),
            camera(),
        ])));
        let slide = frame.slide.as_deref().unwrap();
        let layout = crate::layout_behind(slide, &frame.theme, frame.version).unwrap();
        let objects = [slide.objects.as_slice(), layout.objects.as_slice()];
        let frames = sp_video::Frames::Web(Default::default());
        frame.slide_video = crate::web_boxes_wanted(&objects, true, &[], &[])
            .into_iter()
            .filter(|(_, _, _, _, live)| *live)
            .map(|(key, ..)| (key, frames.clone()))
            .collect();
        let mut ndi = Vec::new();
        for objects in objects {
            crate::ndi_in::wanted_in(objects, &mut ndi);
        }
        frame.ndi = ndi.into_iter().map(|(source, _)| source).collect();
        if crate::mirror::wanted_in(&layout.objects) {
            frame.ndi.push(MIRROR_SOURCE.to_owned());
        }
        assert_eq!(frame.slide_video.len(), 1);
        assert_eq!(frame.ndi, ["Camera (Wide)", MIRROR_SOURCE]);
        let mut docs = ThemeDocs::default();
        let expected = vec![LeftOut::Ndi("Camera (Wide)".to_owned()), LeftOut::Web, LeftOut::Mirror];
        assert_eq!(FrameWire::from_frame(&frame, &mut docs).0.left_out, expected);

        // This report uses the file key. An empty frame handle stands in for each decoder.
        frame.slide_video.extend([("cloud.mp4".to_owned(), frames.clone()), ("rain.mp4".to_owned(), frames)]);
        let mut expected = expected;
        expected.insert(0, LeftOut::SlideVideo);
        assert_eq!(FrameWire::from_frame(&frame, &mut docs).0.left_out, expected);

        frame.version = None;
        frame.slide_video.clear();
        assert_eq!(frame.ndi.pop().as_deref(), Some(MIRROR_SOURCE));
        assert_eq!(FrameWire::from_frame(&frame, &mut docs).0.left_out, [LeftOut::Ndi("Camera (Wide)".to_owned())]);
    }

    #[test]
    fn rewrite_files_touches_only_paths() {
        let mut picture = Object::image("pictures/cloud.png".to_owned(), "pictures/cloud.png".to_owned(), 48, 32);
        if let ObjectKind::Image { file_name, .. } = &mut picture.kind {
            *file_name = Some("cloud.png".to_owned());
        }
        let video = Object::image("videos/cloud.mp4".to_owned(), "Cloud video".to_owned(), 32, 18);
        let mut slide = Slide::new(vec![
            picture.clone(),
            video.clone(),
            Object::text(Role::primary(), "pictures/cloud.png"),
            Object::web("https://example.com/pictures/cloud.png".to_owned()),
            Object::ndi("Camera (Wide)".to_owned()),
        ]);
        let mut expected = serde_json::to_value(&slide).unwrap();
        expected["objects"][0]["file"] = Value::from("asset:x");
        expected["objects"][1]["file"] = Value::from("asset:x");
        let mut paths = Vec::new();
        rewrite_files(&mut slide, |file| paths.push(std::mem::replace(file, "asset:x".to_owned())));
        assert_eq!(paths, ["pictures/cloud.png", "videos/cloud.mp4"]);
        assert_eq!(serde_json::to_value(&slide).unwrap(), expected);

        let mut theme = Theme::builtin();
        theme.background_picture = Some("pictures/sky.png".to_owned());
        theme.background_picture_name = Some("sky.png".to_owned());
        theme.versions.push(ThemeVersion {
            id: Uuid::from_u128(8),
            name: "Evening".to_owned(),
            templates: vec![theme.templates[0].clone()],
        });
        theme.templates[0].objects.push(picture);
        theme.versions[0].templates[0].objects.push(video);
        let mut expected = serde_json::to_value(&theme).unwrap();
        expected["background_picture"] = Value::from("asset:x");
        expected["templates"][0]["objects"][0]["file"] = Value::from("asset:x");
        expected["versions"][0]["templates"][0]["objects"][0]["file"] = Value::from("asset:x");
        let mut paths = Vec::new();
        rewrite_theme_files(&mut theme, |file| paths.push(std::mem::replace(file, "asset:x".to_owned())));
        assert_eq!(paths, ["pictures/sky.png", "pictures/cloud.png", "videos/cloud.mp4"]);
        assert_eq!(serde_json::to_value(&theme).unwrap(), expected);
    }

    #[test]
    fn unknown_object_kinds_are_counted_and_skipped() {
        let frame = frame();
        let overlay = Overlay { props: vec![song_slide("Please wait")], ..Overlay::default() };
        let mut message = serde_json::to_value(state(&frame, &overlay, &mut ThemeDocs::default()).0).unwrap();
        for path in ["/frame/slide/objects", "/frame/next/objects", "/overlay/props/0/objects"] {
            let objects = message.pointer_mut(path).unwrap().as_array_mut().unwrap();
            objects.insert(0, serde_json::json!({"kind":"hologram","future_setting":42}));
            let (RoomMsg::State(received), count) = RoomMsg::parse(&message.to_string()).unwrap() else {
                panic!("expected a state");
            };
            assert_eq!(count, SkippedObjects { objects: 1, ..SkippedObjects::default() });
            assert_eq!(received.frame.slide.as_ref(), frame.slide.as_deref());
            assert_eq!(received.frame.next.as_ref(), frame.next.as_deref());
            assert_eq!(received.overlay.props, overlay.props);
            message.pointer_mut(path).unwrap().as_array_mut().unwrap().remove(0);
        }
        // An object of a known kind still has to be valid.
        message["frame"]["slide"]["objects"][0]["text"] = Value::Null;
        assert!(RoomMsg::parse(&message.to_string()).is_err());
    }

    #[test]
    fn all_object_kind_tags_are_known() {
        for object in [
            Object::text(Role::primary(), "Test words"),
            Object::shape(Shape::Rectangle),
            Object::image("picture.png".to_owned(), "Picture".to_owned(), 1, 1),
            Object::web("https://example.org/".to_owned()),
            Object::ndi("Camera".to_owned()),
            Object::mirror(),
            Object::screen(None),
        ] {
            // Adding a model variant requires a representative object in this test.
            match &object.kind {
                ObjectKind::Text { .. }
                | ObjectKind::Shape { .. }
                | ObjectKind::Image { .. }
                | ObjectKind::Web { .. }
                | ObjectKind::Ndi { .. }
                | ObjectKind::Mirror { .. }
                | ObjectKind::Screen { .. } => {
                    let mut slide = serde_json::to_value(Slide::new(vec![object])).unwrap();
                    let mut skipped = SkippedObjects::default();
                    read_slide_objects(&mut slide, &mut skipped).unwrap();
                    assert_eq!(skipped, SkippedObjects::default());
                }
            }
        }
    }

    #[test]
    fn theme_documents_skip_unknown_objects_in_all_templates() {
        let mut frame = frame();
        let theme = Arc::make_mut(&mut frame.theme);
        let picture = Object::image("picture.png".to_owned(), "Picture".to_owned(), 1, 1);
        theme.templates[0].objects.push(picture.clone());
        theme.versions[0].templates[0].objects.push(picture);
        let mut json: Value = serde_json::from_str(&theme.to_json()).unwrap();
        for path in ["/theme/templates/0/objects", "/theme/versions/0/templates/0/objects"] {
            let objects = json.pointer_mut(path).unwrap().as_array_mut().unwrap();
            objects.insert(0, serde_json::json!({"kind":"hologram"}));
        }
        json["theme"]["versions"][0]["templates"][0]["objects"][0]["build_out"] =
            serde_json::to_value(Build::of(BuildEffect::Dissolve)).unwrap();
        let json = json.to_string();
        let hash = doc_hash(&json);
        let mut docs = Docs::default();
        for _ in 0..2 {
            assert_eq!(
                docs.insert(hash.clone(), DocKind::Theme, &json).unwrap(),
                // The two pictures' files are emptied as the document is read.
                SkippedObjects { objects: 2, with_builds: 1, names: 2 }
            );
        }

        let mut wire = FrameWire::from_frame(&frame, &mut ThemeDocs::default()).0;
        wire.theme = hash;
        let (rebuilt, missing) = wire.to_frame(&docs);
        assert_eq!(missing, None);
        let mut expected = (*frame.theme).clone();
        assert_eq!(neutralise_theme(&mut expected), 2);
        assert_eq!(*rebuilt.theme, expected);
    }

    #[test]
    fn newer_theme_version_is_refused_by_name() {
        let mut json: Value = serde_json::from_str(&Theme::builtin().to_json()).unwrap();
        let newer = json["version"].as_u64().unwrap() + 1;
        json["version"] = Value::from(newer);
        json["theme"]["templates"][0]["objects"] = serde_json::json!([{"kind":"hologram"}]);
        let json = json.to_string();
        let mut docs = Docs::default();
        let error = docs.insert(doc_hash(&json), DocKind::Theme, &json).unwrap_err();
        assert!(error.contains(&format!("format {newer}")), "{error}");
        assert!(error.contains("newer SoftPresenter"), "{error}");
    }

    #[test]
    fn skipped_objects_with_builds_are_reported_in_status() {
        let timed = Build::of(BuildEffect::Dissolve);
        let clicked = Build { on_click: true, ..timed };
        let text = Object { build_in: Some(clicked), ..Object::text(Role::primary(), "Second click") };
        let mut frame = frame();
        frame.slide = Some(Arc::new(Slide::new(vec![text])));
        frame.build_step = 1;
        let mut message =
            serde_json::to_value(state(&frame, &Overlay::default(), &mut ThemeDocs::default()).0).unwrap();
        let objects = message["frame"]["slide"]["objects"].as_array_mut().unwrap();
        drop(objects.splice(
            ..0,
            [
                serde_json::json!({"kind":"hologram", "build_in":clicked, "build_out":timed}),
                serde_json::json!({"kind":"hologram", "build_in":timed}),
                serde_json::json!({"kind":"hologram", "build_out":null}),
            ],
        ));
        let (RoomMsg::State(received), skipped) = RoomMsg::parse(&message.to_string()).unwrap() else {
            panic!("expected a state");
        };
        assert_eq!(received.frame.build_step, 1);
        assert_eq!(received.frame.slide.unwrap().click_steps(), [[(0, true)]]);
        let status = RoomMsg::Status {
            applied: None,
            shown_seq: None,
            state_hash: None,
            unknown_objects: skipped.objects,
            unknown_objects_with_builds: skipped.with_builds,
            left_out: Vec::new(),
            missing: Vec::new(),
        };
        let json = serde_json::to_string(&status).unwrap();
        let (status, _) = RoomMsg::parse(&json).unwrap();
        assert!(matches!(status, RoomMsg::Status { unknown_objects: 3, unknown_objects_with_builds: 2, .. }));
    }

    #[test]
    fn limits_refuse_large_or_deep_messages() {
        let oversized = format!(r#"{{"t":"refused","why":"{}"}}"#, "é".repeat(MOST_TEXT_BYTES / 2));
        assert!(RoomMsg::parse(&oversized).unwrap_err().contains("bytes"));

        let mut message =
            serde_json::to_value(state(&frame(), &Overlay::default(), &mut ThemeDocs::default()).0).unwrap();
        let objects = &mut message["frame"]["slide"]["objects"];
        // The limit applies before unknown objects are removed.
        *objects = Value::Array(vec![serde_json::json!({"kind":"hologram"}); MOST_OBJECTS_PER_SLIDE]);
        assert_eq!(
            RoomMsg::parse(&message.to_string()).unwrap().1,
            SkippedObjects { objects: MOST_OBJECTS_PER_SLIDE as u32, ..SkippedObjects::default() }
        );
        message["frame"]["slide"]["objects"].as_array_mut().unwrap().push(serde_json::json!({"kind":"hologram"}));
        assert!(RoomMsg::parse(&message.to_string()).unwrap_err().contains("objects"));
        message["frame"]["slide"]["objects"] = Value::Array(Vec::new());

        // At most 64 props.
        let prop = serde_json::to_value(song_slide("A notice")).unwrap();
        message["overlay"]["props"] = Value::Array(vec![prop; MOST_PROPS]);
        assert!(RoomMsg::parse(&message.to_string()).is_ok());
        message["overlay"]["props"].as_array_mut().unwrap().push(serde_json::to_value(song_slide("One more")).unwrap());
        assert!(RoomMsg::parse(&message.to_string()).unwrap_err().contains("props"));

        let too_deep = format!(r#"{{"t":"refused","why":"test","extra":{}0{}}}"#, "[".repeat(150), "]".repeat(150));
        assert!(RoomMsg::parse(&too_deep).unwrap_err().contains("recursion limit"));
    }

    #[test]
    fn rebuilt_frame_paints_the_same_pixels() {
        const W: u32 = 640;
        const H: u32 = 360;
        let frame = Frame { words_hidden: false, ..frame() };
        let mut out = ThemeDocs::default();
        let (message, doc) = state(&frame, &Overlay::default(), &mut out);
        let text = serde_json::to_string(&message).unwrap();
        let docs = receive_docs(&doc);
        let (RoomMsg::State(received), skipped) = RoomMsg::parse(&text).unwrap() else {
            panic!("expected a state");
        };
        assert_eq!(skipped, SkippedObjects::default());
        let (rebuilt, missing) = received.frame.to_frame(&docs);
        assert_eq!(missing, None);
        let paint = |frame: &Frame| {
            let values = crate::links::Values {
                title: frame.about.title.as_deref(),
                group: frame.about.group.as_deref(),
                next: frame.next.as_deref(),
                ..crate::links::Values::default()
            };
            let slide = crate::output::drawn_slide(
                frame.slide.as_deref().unwrap(),
                &frame.theme,
                frame.version,
                BuildClock::settled(frame.build_step),
                &values,
                frame.words_hidden,
                frame.end_mark,
            );
            let layers = Layers {
                slide: Some(&slide),
                media: frame.media.as_ref(),
                media_fit: frame.media_fit,
                ndi_media: frame.ndi_media.as_deref(),
                ..Layers::default()
            };
            let built = sp_render::build_layers(&mut Fonts::bundled_only(), &layers, &frame.theme, W, H);
            ProcessorPainter::new().paint(&built.scene, W, H, false, &[]).unwrap().to_vec()
        };
        let main_pixels = paint(&frame);
        assert_eq!(main_pixels.len(), (W * H * 4) as usize);
        let (pixels, _) = main_pixels.as_chunks::<4>();
        let background = pixels[0];
        assert!(pixels.iter().any(|&pixel| pixel != background));
        assert!(main_pixels == paint(&rebuilt), "The room frame painted different pixels");
    }

    /// What 7.2 asks of a path off the wire: the box's picture loader takes whole paths, so
    /// every name a main could choose is emptied as the message is read, whatever it looks like.
    #[test]
    fn names_off_the_wire_are_emptied_before_the_box_reads_them() {
        let names = [
            "/etc/passwd".to_owned(),
            "../x".to_owned(),
            "bare.png".to_owned(),
            format!("asset:{}", "a".repeat(64)),
            "asset:abc".to_owned(),
            format!("asset:{}", "G".repeat(64)),
            "Media/clip.mp4".to_owned(),
        ];
        let pictures = || -> Vec<Object> {
            let mut objects: Vec<Object> =
                names.iter().map(|name| Object::image(name.clone(), "Picture".to_owned(), 4, 4)).collect();
            objects.push(Object::web("https://example.org/captions".to_owned()));
            objects.push(Object::ndi("CAMERA (Wide)".to_owned()));
            objects
        };
        let mut message =
            serde_json::to_value(state(&frame(), &Overlay::default(), &mut ThemeDocs::default()).0).unwrap();
        let slide = serde_json::to_value(Slide::new(pictures())).unwrap();
        message["frame"]["slide"] = slide.clone();
        message["frame"]["next"] = slide.clone();
        message["overlay"]["props"] = Value::Array(vec![slide]);
        let (RoomMsg::State(received), skipped) = RoomMsg::parse(&message.to_string()).unwrap() else {
            panic!("expected a state");
        };
        let each = names.len() as u32 + 2;
        assert_eq!(skipped.names, 3 * each);
        let slides = received.frame.slide.iter().chain(&received.frame.next).chain(&received.overlay.props);
        for slide in slides {
            for object in &slide.objects {
                match &object.kind {
                    ObjectKind::Image { file, .. } => assert_eq!(file, "", "a picture's file reaches the box"),
                    ObjectKind::Web { url } => assert_eq!(url, ""),
                    ObjectKind::Ndi { source, .. } => assert_eq!(source, ""),
                    other => panic!("{other:?}"),
                }
            }
        }

        // A theme document's background picture and template pictures, the same.
        let mut theme = Theme::builtin();
        theme.background_picture = Some("/etc/passwd".to_owned());
        theme.templates[0].objects.extend(pictures());
        let json = theme.to_json();
        let mut docs = Docs::default();
        let skipped = docs.insert(doc_hash(&json), DocKind::Theme, &json).unwrap();
        assert_eq!(skipped.names, 1 + each);
        let mut wire = FrameWire::from_frame(&frame(), &mut ThemeDocs::default()).0;
        wire.theme = doc_hash(&json);
        let (received, _) = wire.to_frame(&docs);
        assert_eq!(received.theme.background_picture, None);
        for object in received.theme.all_templates().flat_map(|template| &template.objects) {
            if let ObjectKind::Image { file, .. } | ObjectKind::Web { url: file } = &object.kind {
                assert_eq!(file, "");
            }
        }
    }

    /// The main sends no path of its own computer, nor a web page's address: pictures are left
    /// out in slice 1 and said so; NDI names stay, for the box's status.
    #[test]
    fn the_main_sends_no_paths() {
        let mut frame = frame();
        let theme = Arc::make_mut(&mut frame.theme);
        theme.background_picture = Some("/Users/someone/Pictures/sky.png".to_owned());
        theme.templates[0].objects.push(Object::image(
            "/Users/someone/Pictures/logo.png".to_owned(),
            "logo.png".to_owned(),
            4,
            4,
        ));
        frame.slide = Some(Arc::new(Slide::new(vec![
            Object::text(Role::primary(), "Welcome"),
            Object::image("/Users/someone/Pictures/cross.png".to_owned(), "cross.png".to_owned(), 4, 4),
            Object::web("https://example.org/live/secret-code".to_owned()),
        ])));
        let overlay = Overlay {
            props: vec![Slide::new(vec![Object::image(
                "C:\\Users\\someone\\prop.png".to_owned(),
                "prop".to_owned(),
                4,
                4,
            )])],
            ..Overlay::default()
        };
        let (message, doc) = state(&frame, &overlay, &mut ThemeDocs::default());
        let RoomMsg::State(sent) = &message else { panic!("a state") };
        assert!(sent.frame.left_out.contains(&LeftOut::Pictures), "{:?}", sent.frame.left_out);
        let text = serde_json::to_string(&message).unwrap();
        for said in [&text, &doc.json.to_string()] {
            for path in ["/Users/someone", "Users\\\\someone", "secret-code"] {
                assert!(!said.contains(path), "{path} travels: {said}");
            }
        }
        // The words and the names of the pictures still go.
        assert!(text.contains("Welcome") && text.contains("cross.png"), "{text}");
    }

    /// The box keeps at most MOST_DOCS documents, letting the oldest the state doesn't need go.
    #[test]
    fn the_box_keeps_a_few_documents() {
        let docs_of = |count: usize| -> Vec<(String, String)> {
            (0..count)
                .map(|n| {
                    let mut theme = Theme::builtin();
                    theme.name = format!("Theme {n}");
                    let json = theme.to_json();
                    (doc_hash(&json), json)
                })
                .collect()
        };
        let all = docs_of(MOST_DOCS + 2);
        let mut docs = Docs::default();
        let first = vec![all[0].0.clone()];
        for (hash, json) in &all {
            docs.insert_keeping(hash.clone(), DocKind::Theme, json, &first).unwrap();
            assert!(docs.len() <= MOST_DOCS);
        }
        assert_eq!(docs.len(), MOST_DOCS);
        // The one the state needs stayed; the next oldest went.
        assert!(docs.themes.contains_key(&all[0].0) && !docs.themes.contains_key(&all[1].0));
        // Every one held needed: a new one is refused, nothing let go.
        let held: Vec<String> = docs.order.clone();
        let (hash, json) = &docs_of(MOST_DOCS + 3)[MOST_DOCS + 2];
        assert!(docs.insert_keeping(hash.clone(), DocKind::Theme, json, &held).is_err());
        assert_eq!(docs.len(), MOST_DOCS);
    }
}
