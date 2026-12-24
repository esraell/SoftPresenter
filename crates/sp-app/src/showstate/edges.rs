//! The edges that need the app as a whole to say: what went on screen, from what the app has
//! just done (the rest are said where they happen, with [`super::emit`]).

use serde_json::json;
use sp_engine::SlideRef;
use sp_model::Uuid;

impl crate::App {
    /// The slide on screen changed (from `before`): said as `slide.changed`, and as
    /// `item.changed` first when it is another song or passage.
    pub(crate) fn say_slide_changed(&self, before: Option<SlideRef>) {
        let live = self.show.live();
        let song = live.and_then(|at| self.show.presentations().get(at.presentation));
        let title = song.map(|song| song.title.as_str());
        let item = self.live_item();
        let number = item.as_ref().map(|(_, number)| *number);
        if live.map(|at| at.presentation) != before.map(|at| at.presentation) {
            let playlist = item.as_ref().map(|(name, _)| name.as_str());
            super::emit("item.changed", json!({"song": title, "playlist": playlist, "item": number}));
        }
        let (group, label) = live
            .zip(song)
            .and_then(|(at, song)| song.slide(at.slide))
            .map(|(group, slide)| ((!group.name.is_empty()).then(|| group.name.clone()), slide.label.clone()))
            .unwrap_or_default();
        super::emit(
            "slide.changed",
            json!({
                "song": title,
                "item": number,
                "slide": live.map(|at| at.slide + 1),
                "slides": song.map(|song| song.slide_count()),
                "group": group,
                "label": label,
            }),
        );
    }

    /// Media went on the media layer (another than `before`): said as `media.started`.
    pub(crate) fn say_media_started(&self, before: Option<Uuid>) {
        let Some(item) = self.show.live_media().and_then(|at| self.show.media().get(at)) else { return };
        if Some(item.id) == before {
            return;
        }
        let kind = if item.ndi.is_some() {
            "source"
        } else if crate::media::is_video(&item.path) {
            "video"
        } else {
            "picture"
        };
        super::emit("media.started", json!({"id": item.id.to_string(), "name": item.name, "kind": kind}));
    }
}
