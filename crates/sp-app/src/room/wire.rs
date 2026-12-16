//! The picture description shared by the main and a room's follower.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sp_model::{ImageFit, Object, ObjectKind, Slide, Theme, Transition, Uuid};

use crate::{
    messages,
    output::{Frame, Overlay},
    props::TestPattern,
    stage::About,
    timers::Timer,
};

pub const MOST_TEXT_BYTES: usize = 1 << 20;
pub const MOST_OBJECTS_PER_SLIDE: usize = 2000;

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
        left_out: Vec<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PainterInfo {
    pub kind: String,
    pub version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Serialize, Deserialize)]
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
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OverlayWire {
    pub message: Option<(String, messages::Look)>,
    pub stage_message: Option<String>,
    /// Timer settings travel with the overlay. Timer's serde skips its run state.
    pub timers: Vec<Timer>,
    pub clock_12: bool,
    pub props: Vec<Slide>,
    pub copyright: Option<String>,
    pub test_pattern: Option<TestPattern>,
}

impl RoomMsg {
    /// Reads one message and counts the unrecognised objects skipped across its slides.
    pub fn parse(text: &str) -> Result<(RoomMsg, u32), String> {
        if text.len() > MOST_TEXT_BYTES {
            return Err(format!("Room message exceeds {MOST_TEXT_BYTES} bytes"));
        }
        // Keep serde_json's default nesting limit, including inside objects we might skip.
        let mut message: Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
        let mut unknown = 0;
        if message.get("t").and_then(Value::as_str) == Some("state") {
            for path in ["/frame/slide", "/frame/next"] {
                if let Some(slide) = message.pointer_mut(path) {
                    unknown += read_slide_objects(slide)?;
                }
            }
            if let Some(props) = message.pointer_mut("/overlay/props").and_then(Value::as_array_mut) {
                for slide in props {
                    unknown += read_slide_objects(slide)?;
                }
            }
        }
        let message = serde_json::from_value(message).map_err(|err| err.to_string())?;
        Ok((message, unknown))
    }
}

fn read_slide_objects(slide: &mut Value) -> Result<u32, String> {
    let Some(objects) = slide.get_mut("objects").and_then(Value::as_array_mut) else {
        // Let the ordinary deserialiser diagnose malformed slides.
        return Ok(0);
    };
    let count = objects.len();
    if count > MOST_OBJECTS_PER_SLIDE {
        return Err(format!("Room slide exceeds {MOST_OBJECTS_PER_SLIDE} objects"));
    }
    objects.retain(|object| match object.get("kind").and_then(Value::as_str) {
        // ObjectKind is flattened into each Object. Keep this list in step with its tags.
        Some(kind) => matches!(kind, "text" | "shape" | "image" | "web" | "ndi" | "mirror" | "screen"),
        None => true,
    });
    Ok((count - objects.len()) as u32)
}

/// Theme documents already received by a follower.
#[derive(Default)]
pub struct Docs {
    themes: HashMap<String, Arc<Theme>>,
}

impl Docs {
    pub fn insert(&mut self, hash: String, kind: DocKind, json: &str) -> Result<(), String> {
        if doc_hash(json) != hash {
            return Err(format!("Room document does not match its hash {hash}"));
        }
        match kind {
            DocKind::Theme => {
                if let std::collections::hash_map::Entry::Vacant(entry) = self.themes.entry(hash) {
                    let theme = Theme::from_json(json).map_err(|err| format!("Room theme {}: {err}", entry.key()))?;
                    entry.insert(Arc::new(theme));
                }
            }
        }
        Ok(())
    }
}

/// Theme documents queued for a follower, with hashes remembered across states.
#[derive(Default)]
pub struct DocsOut {
    seen: HashSet<String>,
    pending: Vec<RoomMsg>,
}

impl DocsOut {
    fn theme(&mut self, theme: &Theme) -> String {
        let json = theme.to_json();
        let hash = doc_hash(&json);
        if self.seen.insert(hash.clone()) {
            self.pending.push(RoomMsg::Doc { hash: hash.clone(), kind: DocKind::Theme, json });
        }
        hash
    }

    /// Take the new documents to send before the state that needs them.
    pub fn take_pending(&mut self) -> Vec<RoomMsg> {
        std::mem::take(&mut self.pending)
    }
}

fn doc_hash(json: &str) -> String {
    format!("{:x}", Sha256::digest(json.as_bytes()))
}

impl FrameWire {
    pub fn from_frame(frame: &Frame, docs: &mut DocsOut) -> FrameWire {
        let mut left_out = Vec::new();
        if frame.media.is_some() || frame.video.is_some() {
            left_out.push(LeftOut::Media);
        }
        left_out.extend(frame.slide_video.iter().map(|_| LeftOut::SlideVideo));
        if frame.ndi_media.is_some() {
            left_out.push(LeftOut::NdiMedia);
        }
        left_out.extend(frame.ndi.iter().cloned().map(LeftOut::Ndi));
        if let Some(slide) = &frame.slide {
            for object in &slide.objects {
                match &object.kind {
                    ObjectKind::Ndi { source, .. } => {
                        let item = LeftOut::Ndi(source.clone());
                        if !left_out.contains(&item) {
                            left_out.push(item);
                        }
                    }
                    ObjectKind::Web { .. } => left_out.push(LeftOut::Web),
                    ObjectKind::Mirror { .. } => left_out.push(LeftOut::Mirror),
                    _ => {}
                }
            }
        }
        FrameWire {
            slide: frame.slide.as_deref().cloned(),
            next: frame.next.as_deref().cloned(),
            theme: docs.theme(&frame.theme),
            version: frame.version,
            enabled: frame.enabled,
            transition: frame.transition,
            media_transition: frame.media_transition,
            usual: frame.usual,
            about: frame.about.clone(),
            build_step: frame.build_step,
            words_hidden: frame.words_hidden,
            end_mark: frame.end_mark,
            voxlive: frame.voxlive,
            media_fit: frame.media_fit,
            left_out,
        }
    }

    pub fn to_frame(&self, docs: &Docs) -> Result<Frame, String> {
        let theme = docs.themes.get(&self.theme).ok_or_else(|| format!("Missing room theme {}", self.theme))?;
        Ok(Frame {
            media: None,
            video: None,
            slide_video: Vec::new(),
            ndi_media: None,
            ndi: Vec::new(),
            slide: self.slide.clone().map(Arc::new),
            next: self.next.clone().map(Arc::new),
            theme: theme.clone(),
            version: self.version,
            enabled: self.enabled,
            transition: self.transition,
            media_transition: self.media_transition,
            usual: self.usual,
            about: self.about.clone(),
            build_step: self.build_step,
            words_hidden: self.words_hidden,
            end_mark: self.end_mark,
            voxlive: self.voxlive,
            media_fit: self.media_fit,
        })
    }
}

impl OverlayWire {
    pub fn from_overlay(overlay: &Overlay) -> OverlayWire {
        OverlayWire {
            message: overlay.message.clone(),
            stage_message: overlay.stage_message.clone(),
            timers: overlay.timers.clone(),
            clock_12: overlay.clock_12,
            props: overlay.props.clone(),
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
        }
    }
}

/// Visit the file paths of pictures and video boxes on a slide.
pub fn rewrite_files(slide: &mut Slide, f: impl FnMut(&mut String)) {
    rewrite_object_files(&mut slide.objects, f);
}

/// Visit the background and the file paths in all of a theme's templates.
pub fn rewrite_theme_files(theme: &mut Theme, mut f: impl FnMut(&mut String)) {
    if let Some(background) = &mut theme.background_picture {
        f(background);
    }
    for template in theme.all_templates_mut() {
        rewrite_object_files(&mut template.objects, &mut f);
    }
}

fn rewrite_object_files(objects: &mut [Object], mut f: impl FnMut(&mut String)) {
    for object in objects {
        if let ObjectKind::Image { file, .. } = &mut object.kind {
            f(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sp_model::{BuildClock, Rgba, Role, ThemeVersion, TransitionKind};
    use sp_render::{Fonts, Layers, Picture, ProcessorPainter};

    fn song_slide(words: &str) -> Slide {
        Slide::new(vec![Object::text(Role::primary(), words)])
    }

    fn frame() -> Frame {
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
            words_hidden: true,
            end_mark: Some(1000.0),
            voxlive: true,
            media_fit: ImageFit::Stretch,
        }
    }

    fn state(frame: &Frame, overlay: &Overlay, docs: &mut DocsOut) -> RoomMsg {
        let frame = FrameWire::from_frame(frame, docs);
        RoomMsg::State(RoomState {
            epoch: "evening-service".to_owned(),
            seq: 23,
            main_ms: 1200,
            docs: vec![frame.theme.clone()],
            frame,
            overlay: OverlayWire::from_overlay(overlay),
        })
    }

    fn receive_docs(out: &mut DocsOut) -> Docs {
        let mut docs = Docs::default();
        let pending = out.take_pending();
        assert_eq!(pending.len(), 1);
        for message in pending {
            let text = serde_json::to_string(&message).unwrap();
            let (RoomMsg::Doc { hash, kind, json }, 0) = RoomMsg::parse(&text).unwrap() else {
                panic!("expected a theme document");
            };
            assert_eq!(hash, doc_hash(&json));
            assert!(docs.insert(hash.clone(), kind, "{}").is_err());
            docs.insert(hash, kind, &json).unwrap();
        }
        docs
    }

    #[test]
    fn frame_and_overlay_round_trip() {
        let frame = frame();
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
        };

        let mut out = DocsOut::default();
        let message = state(&frame, &overlay, &mut out);
        let docs = receive_docs(&mut out);
        let text = serde_json::to_string(&message).unwrap();
        assert!(text.starts_with(r#"{"t":"state","epoch":"evening-service","#));
        let (RoomMsg::State(received), count) = RoomMsg::parse(&text).unwrap() else {
            panic!("expected a state");
        };
        assert_eq!(count, 0);
        assert_eq!(received.epoch, "evening-service");
        assert_eq!(received.seq, 23);
        assert_eq!(received.main_ms, 1200);
        assert_eq!(received.docs, vec![received.frame.theme.clone()]);

        let missing = received.frame.to_frame(&Docs::default()).err().expect("theme is missing");
        assert!(missing.contains(&received.frame.theme));
        let rebuilt = received.frame.to_frame(&docs).unwrap();
        assert_eq!(rebuilt.slide, frame.slide);
        assert_eq!(rebuilt.next, frame.next);
        assert_eq!(rebuilt.theme, frame.theme);
        assert_eq!(rebuilt.version, frame.version);
        assert_eq!(rebuilt.enabled, frame.enabled);
        assert_eq!(rebuilt.transition, frame.transition);
        assert_eq!(rebuilt.media_transition, frame.media_transition);
        assert_eq!(rebuilt.usual, frame.usual);
        assert_eq!(rebuilt.about, frame.about);
        assert_eq!(rebuilt.build_step, frame.build_step);
        assert_eq!(rebuilt.words_hidden, frame.words_hidden);
        assert_eq!(rebuilt.end_mark, frame.end_mark);
        assert_eq!(rebuilt.voxlive, frame.voxlive);
        assert_eq!(rebuilt.media_fit, frame.media_fit);
        assert!(received.frame.left_out.is_empty());

        let restored_overlay = received.overlay.into_overlay();
        assert_eq!(restored_overlay.timers[0].value(now, 0), overlay.timers[0].value(now, 0));
        let mut expected = overlay;
        expected.timers[0].reset(0);
        assert_eq!(restored_overlay, expected);

        assert_eq!(FrameWire::from_frame(&rebuilt, &mut out).theme, received.frame.theme);
        assert!(out.take_pending().is_empty());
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
        let mut out = DocsOut::default();
        let message = state(&frame, &Overlay::default(), &mut out);
        let docs = receive_docs(&mut out);
        let (RoomMsg::State(received), 0) = RoomMsg::parse(&serde_json::to_string(&message).unwrap()).unwrap() else {
            panic!("expected a state");
        };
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
        let rebuilt = received.frame.to_frame(&docs).unwrap();
        assert!(rebuilt.media.is_none());
        assert!(rebuilt.video.is_none());
        assert!(rebuilt.slide_video.is_empty());
        assert!(rebuilt.ndi_media.is_none());
        assert!(rebuilt.ndi.is_empty());
        assert_eq!(rebuilt.slide, frame.slide);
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
        let mut message = serde_json::to_value(state(&frame, &overlay, &mut DocsOut::default())).unwrap();
        for path in ["/frame/slide/objects", "/frame/next/objects", "/overlay/props/0/objects"] {
            let objects = message.pointer_mut(path).unwrap().as_array_mut().unwrap();
            objects.insert(0, serde_json::json!({"kind":"hologram","future_setting":42}));
            let (RoomMsg::State(received), count) = RoomMsg::parse(&message.to_string()).unwrap() else {
                panic!("expected a state");
            };
            assert_eq!(count, 1);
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
    fn limits_refuse_large_or_deep_messages() {
        let oversized = format!(r#"{{"t":"refused","why":"{}"}}"#, "é".repeat(MOST_TEXT_BYTES / 2));
        assert!(RoomMsg::parse(&oversized).unwrap_err().contains("bytes"));

        let mut message = serde_json::to_value(state(&frame(), &Overlay::default(), &mut DocsOut::default())).unwrap();
        let objects = &mut message["frame"]["slide"]["objects"];
        // The limit applies before unknown objects are removed.
        *objects = Value::Array(vec![serde_json::json!({"kind":"hologram"}); MOST_OBJECTS_PER_SLIDE]);
        assert_eq!(RoomMsg::parse(&message.to_string()).unwrap().1, MOST_OBJECTS_PER_SLIDE as u32);
        message["frame"]["slide"]["objects"].as_array_mut().unwrap().push(serde_json::json!({"kind":"hologram"}));
        assert!(RoomMsg::parse(&message.to_string()).unwrap_err().contains("objects"));

        let too_deep = format!(r#"{{"t":"refused","why":"test","extra":{}0{}}}"#, "[".repeat(150), "]".repeat(150));
        assert!(RoomMsg::parse(&too_deep).unwrap_err().contains("recursion limit"));
    }

    #[test]
    fn rebuilt_frame_paints_the_same_pixels() {
        const W: u32 = 640;
        const H: u32 = 360;
        let frame = Frame { words_hidden: false, ..frame() };
        let mut out = DocsOut::default();
        let text = serde_json::to_string(&state(&frame, &Overlay::default(), &mut out)).unwrap();
        let docs = receive_docs(&mut out);
        let (RoomMsg::State(received), 0) = RoomMsg::parse(&text).unwrap() else {
            panic!("expected a state");
        };
        let rebuilt = received.frame.to_frame(&docs).unwrap();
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
}
