//! What is on the screens, by kind: one answer, worked out afresh each time it is asked
//! ([`crate::App::on_screen`]), for everything that must not restart SoftPresenter or reset the
//! computer's network while anything is up: the public updater (Update and Restart, a version
//! going in at quit, the daily check), a development build's updater (which reads the answer the
//! window's loop last kept, `updates::on_screen_now`), and NDI's installer on Windows.
//!
//! Counted, each by its kind: the slide (a song, a Bible verse, live captions), the media (a
//! picture, or a video; a camera or an NDI source counts as a video), an announcement, a prop, a
//! message, the stage message, and a web page on the screens. Not counted: the Backdrop (no layer:
//! `backdrop.rs`), the stage layout itself and what it draws (its clock, its timers, a web page
//! in it), pages loaded ahead for what comes next, and sound. So whatever is counted, the window's
//! Clear All takes off, and once it has, nothing is on screen. A screen switched off doesn't make
//! what is on it not count.

use std::time::{Duration, Instant};

use crate::i18n::{t, tf};

/// A kind of thing that can be on the screens, in the order a list of them names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Up {
    Song,
    Verse,
    Captions,
    Video,
    Picture,
    Announcement,
    Prop,
    Message,
    StageMessage,
    WebPage,
}

impl Up {
    pub const ALL: [Up; 10] = [
        Up::Song,
        Up::Verse,
        Up::Captions,
        Up::Video,
        Up::Picture,
        Up::Announcement,
        Up::Prop,
        Up::Message,
        Up::StageMessage,
        Up::WebPage,
    ];

    const fn bit(self) -> u16 {
        1 << self as u16
    }

    /// Its name for the command line, never translated.
    pub fn code(self) -> &'static str {
        match self {
            Up::Song => "song",
            Up::Verse => "verse",
            Up::Captions => "captions",
            Up::Video => "video",
            Up::Picture => "picture",
            Up::Announcement => "announcement",
            Up::Prop => "prop",
            Up::Message => "message",
            Up::StageMessage => "stage_message",
            Up::WebPage => "web_page",
        }
    }

    /// Its name inside a sentence that names two ("a song", "the stage message").
    fn name(self) -> &'static str {
        match self {
            Up::Song => t("settings.onscreen.song", "a song"),
            Up::Verse => t("settings.onscreen.verse", "a Bible verse"),
            Up::Captions => t("settings.onscreen.captions", "live captions"),
            Up::Video => t("settings.onscreen.video", "a video"),
            Up::Picture => t("settings.onscreen.picture", "a picture"),
            Up::Announcement => t("settings.onscreen.announcement", "an announcement"),
            Up::Prop => t("settings.onscreen.prop", "a prop"),
            Up::Message => t("settings.onscreen.message", "a message"),
            Up::StageMessage => t("settings.onscreen.stage_message", "the stage message"),
            Up::WebPage => t("settings.onscreen.web_page", "a web page"),
        }
    }

    /// The sentence that says it alone is on screen.
    fn alone(self) -> &'static str {
        match self {
            Up::Song => t("settings.onscreen.song.alone", "A song is on screen."),
            Up::Verse => t("settings.onscreen.verse.alone", "A Bible verse is on screen."),
            Up::Captions => t("settings.onscreen.captions.alone", "Live captions are on screen."),
            Up::Video => t("settings.onscreen.video.alone", "A video is on screen."),
            Up::Picture => t("settings.onscreen.picture.alone", "A picture is on screen."),
            Up::Announcement => t("settings.onscreen.announcement.alone", "An announcement is on screen."),
            Up::Prop => t("settings.onscreen.prop.alone", "A prop is on screen."),
            Up::Message => t("settings.onscreen.message.alone", "A message is on screen."),
            Up::StageMessage => t("settings.onscreen.stage_message.alone", "The stage message is on screen."),
            Up::WebPage => t("settings.onscreen.web_page.alone", "A web page is on screen."),
        }
    }
}

/// What is on the screens: the kinds up, each once. Empty when nothing is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OnScreen(u16);

impl OnScreen {
    pub const NOTHING: OnScreen = OnScreen(0);

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn has(self, up: Up) -> bool {
        self.0 & up.bit() != 0
    }

    /// The same, with `up` too.
    #[must_use]
    pub const fn with(self, up: Up) -> OnScreen {
        OnScreen(self.0 | up.bit())
    }

    /// The same, with `up` too when `when`.
    #[must_use]
    pub const fn with_if(self, up: Up, when: bool) -> OnScreen {
        if when { self.with(up) } else { self }
    }

    /// The kinds up, in the order they are named.
    pub fn kinds(self) -> impl Iterator<Item = Up> {
        Up::ALL.into_iter().filter(move |up| self.has(*up))
    }

    /// Their names for the command line (`sp update`'s `on_screen`).
    pub fn codes(self) -> Vec<&'static str> {
        self.kinds().map(Up::code).collect()
    }

    /// As kept in a number (for one kept between threads).
    pub fn bits(self) -> u16 {
        self.0
    }

    pub fn from_bits(bits: u16) -> OnScreen {
        let all = Up::ALL.iter().fold(0, |all, up| all | up.bit());
        OnScreen(bits & all)
    }

    /// What is up, in plain words, as the keys that would clear it say under them: "A picture is
    /// on screen.", "A song and a picture are on screen.", and past two, the first two "and
    /// more". Empty when nothing is.
    pub fn words(self) -> String {
        let mut kinds = self.kinds();
        let (Some(one), other, more) = (kinds.next(), kinds.next(), kinds.next().is_some()) else {
            return String::new();
        };
        let Some(other) = other else { return one.alone().to_owned() };
        let names = [("one", one.name()), ("other", other.name())];
        let said = if more {
            tf("settings.onscreen.more", "{one}, {other} and more are on screen.", &names)
        } else {
            tf("settings.onscreen.two", "{one} and {other} are on screen.", &names)
        };
        capitalised(&said)
    }

    /// One of each wording [`OnScreen::words`] can have, for keeping the room the longest takes.
    pub fn every_wording() -> Vec<OnScreen> {
        let mut all = Vec::new();
        for (at, one) in Up::ALL.iter().enumerate() {
            let alone = OnScreen::NOTHING.with(*one);
            all.push(alone);
            for (after, other) in Up::ALL.iter().enumerate().skip(at + 1) {
                let two = alone.with(*other);
                all.push(two);
                if let Some(third) = Up::ALL.get(after + 1) {
                    all.push(two.with(*third));
                }
            }
        }
        all
    }
}

/// `text` with its first letter a capital (a name that begins a sentence: "a song and…").
fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The kind of slide on screen, from what `App::kind_of` calls its presentation: a Bible
/// passage, VoxLive's captions, or else a song (one from the library or the catalog, or a
/// presentation brought in as slides).
pub fn slide(kind: &str) -> Up {
    match kind {
        "passage" => Up::Verse,
        "voxlive" => Up::Captions,
        _ => Up::Song,
    }
}

/// The kind of media on screen: a video (a camera or an NDI source too), or a picture.
pub fn media(item: &sp_model::MediaItem) -> Up {
    if item.ndi.is_some() || crate::media::is_video(&item.path) { Up::Video } else { Up::Picture }
}

/// What the window itself puts over the slide: a prop, a message, the stage message.
pub fn overlays(state: &crate::home::HomeState) -> OnScreen {
    OnScreen::NOTHING
        .with_if(Up::Prop, !state.props_live.is_empty())
        .with_if(Up::Message, state.message_live.is_some())
        .with_if(Up::StageMessage, state.stage_message_live)
}

/// Whether a web page is on the screens: one of `pages` (each by its key, and whether the
/// screens take its pictures) going out that isn't a page of the stage layout itself
/// (`stage`, its pages' keys), which, like the clock on it, stays through Clear All. A page
/// loaded ahead is never on the screens.
pub fn web_page<'a>(mut pages: impl Iterator<Item = (&'a str, bool)>, stage: &[String]) -> bool {
    pages.any(|(key, live)| live && !stage.iter().any(|own| own == key))
}

/// The keys of the stage layout's own pages, as the screens are asked for them
/// (`crate::web_pages_wanted` asks for them the same way).
fn stage_pages(state: &crate::home::HomeState) -> Vec<String> {
    let objects = crate::stage::shown_objects(state);
    crate::web_boxes_wanted(&[], false, &[(objects.as_slice(), true, true)], &[])
        .into_iter()
        .filter(|(.., on_screens)| *on_screens)
        .map(|(key, ..)| key)
        .collect()
}

/// What is on the screens, from what holds it: the show's slide (`kind_of` says what its
/// presentation is, as `App::kind_of` does) and media, the window's own layers (`state`),
/// whether an announcement is up, and whether a web page is on the screens ([`web_page`]).
pub fn of(
    show: &sp_engine::Show,
    kind_of: impl Fn(usize) -> &'static str,
    state: Option<&crate::home::HomeState>,
    announcing: bool,
    web: bool,
) -> OnScreen {
    let slide = show.live().map(|at| slide(kind_of(at.presentation)));
    let media = show.live_media().and_then(|at| show.media().get(at)).map(media);
    [slide, media]
        .into_iter()
        .flatten()
        .fold(state.map_or(OnScreen::NOTHING, overlays), OnScreen::with)
        .with_if(Up::Announcement, announcing)
        .with_if(Up::WebPage, web)
}

/// Whether a web page is on the screens, from the pages the screens have (`pages`: each by its
/// key, and whether it is going out) and the window's state, whose stage layout's own pages
/// don't count ([`web_page`]). Cheap while no page is going out: the stage layout's pages are
/// only looked at while one is.
pub fn web_pages<'a>(
    pages: impl Iterator<Item = (&'a str, bool)> + Clone,
    state: Option<&crate::home::HomeState>,
) -> bool {
    pages.clone().any(|(_, live)| live) && {
        let stage = state.map(stage_pages).unwrap_or_default();
        web_page(pages, &stage)
    }
}

/// True once after a key that clears the screens before it restarts or installs (Clear and
/// Restart, Clear and Install) was pressed: the window does its own Clear All.
pub fn clear_asked(state: &mut crate::home::HomeState) -> bool {
    std::mem::take(&mut state.clear_all_asked) | state.ndi_download.take_clear_asked()
}

/// With nothing on the screens for this long, no service is taken to be running: between two songs, or
/// in a prayer, they are empty for less.
const NO_SERVICE_AFTER: Duration = Duration::from_secs(10 * 60);

/// When something was last on the screens, noted each pass of the window's loop.
#[derive(Default)]
pub struct LastUp {
    up: bool,
    at: Option<Instant>,
}

impl LastUp {
    /// Notes whether something is up at `now`.
    pub fn note(&mut self, up: bool, now: Instant) {
        if up || self.up {
            self.at = Some(now);
        }
        self.up = up;
    }

    /// Whether a service may be running: something is up, or was a short while ago.
    pub fn lately(&self, now: Instant) -> bool {
        self.up || self.at.is_some_and(|at| now.saturating_duration_since(at) < NO_SERVICE_AFTER)
    }
}

impl crate::App {
    /// Notes what is on the screens, for [`LastUp`]; each pass of the window's loop does.
    pub(crate) fn note_on_screen(&mut self) {
        self.last_up.note(!self.on_screen().is_empty(), Instant::now());
    }

    /// Whether something is on the screens, or was in the last ten minutes.
    pub(crate) fn on_screen_lately(&mut self) -> bool {
        self.note_on_screen();
        self.last_up.lately(Instant::now())
    }

    /// What is on the screens now, by kind: this module's one answer. Cheap enough for every
    /// pass of the window's loop: a few looks, and the stage layout's pages only while a page
    /// is on the screens.
    pub(crate) fn on_screen(&self) -> OnScreen {
        let state = self.running.as_ref().map(|running| &running.home_state);
        let web = web_pages(self.web_pages.iter().map(|web| (web.key.as_str(), web.live)), state);
        of(&self.show, |at| self.kind_of(at), state, self.announcing.is_some(), web)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn these(kinds: &[Up]) -> OnScreen {
        kinds.iter().fold(OnScreen::NOTHING, |up, kind| up.with(*kind))
    }

    #[test]
    fn nothing_is_said_of_nothing_and_each_kind_is_said_alone() {
        with_language(Language::English, || {
            assert!(OnScreen::NOTHING.is_empty());
            assert_eq!(OnScreen::NOTHING.words(), "");
            assert_eq!(these(&[Up::Picture]).words(), "A picture is on screen.");
            assert_eq!(these(&[Up::Captions]).words(), "Live captions are on screen.");
            assert_eq!(these(&[Up::StageMessage]).words(), "The stage message is on screen.");
            for up in Up::ALL {
                let alone = these(&[up]);
                assert!(!alone.is_empty() && alone.has(up), "{up:?}");
                assert_eq!(alone.kinds().collect::<Vec<_>>(), [up]);
                assert!(alone.words().ends_with(" on screen."), "{up:?}: {}", alone.words());
            }
        });
    }

    #[test]
    fn two_kinds_are_named_and_past_two_the_first_two_and_more() {
        with_language(Language::English, || {
            assert_eq!(these(&[Up::Picture, Up::Song]).words(), "A song and a picture are on screen.");
            assert_eq!(
                these(&[Up::Message, Up::Song, Up::Prop]).words(),
                "A song, a prop and more are on screen.",
                "in their order, whatever order they came in"
            );
            assert_eq!(
                these(&[Up::StageMessage, Up::WebPage]).words(),
                "The stage message and a web page are on screen."
            );
        });
    }

    #[test]
    fn every_wording_is_kept_room_for_in_every_language() {
        let every = OnScreen::every_wording();
        // Alone, each pair, and each pair with more after it.
        assert_eq!(every.len(), 10 + 45 + 36);
        for language in Language::ALL {
            with_language(language, || {
                let words: Vec<String> = every.iter().map(|up| up.words()).collect();
                for (up, said) in every.iter().zip(&words) {
                    assert!(!said.is_empty(), "{language:?}: {up:?}");
                    assert!(!said.contains('{'), "{language:?}: a name left unfilled: {said}");
                    let first = said.chars().next().expect("words");
                    assert!(!first.is_lowercase(), "{language:?}: a sentence begins with a capital: {said}");
                }
                // Whatever is up says one of them.
                let all = Up::ALL.iter().fold(OnScreen::NOTHING, |up, kind| up.with(*kind));
                assert!(words.contains(&all.words()), "{language:?}");
            });
        }
    }

    #[test]
    fn it_keeps_in_a_number_and_comes_back_the_same() {
        let up = these(&[Up::Verse, Up::Announcement, Up::WebPage]);
        assert_eq!(OnScreen::from_bits(up.bits()), up);
        assert_eq!(OnScreen::from_bits(u16::MAX).kinds().count(), Up::ALL.len(), "no kind it doesn't know");
        assert_eq!(up.codes(), ["verse", "announcement", "web_page"]);
    }

    #[test]
    fn a_slide_is_a_song_a_bible_verse_or_captions_and_media_a_picture_or_a_video() {
        assert_eq!(slide("song"), Up::Song);
        assert_eq!(slide("catalog"), Up::Song);
        assert_eq!(slide("passage"), Up::Verse);
        assert_eq!(slide("voxlive"), Up::Captions);
        let item = |file: &str| sp_model::MediaItem::new(file.to_owned(), file.into());
        assert_eq!(media(&item("Blue.png")), Up::Picture);
        assert_eq!(media(&item("Sunrise.jpg")), Up::Picture);
        assert_eq!(media(&item("Walk.mp4")), Up::Video);
        assert_eq!(media(&item("Loop.mov")), Up::Video);
        let camera = sp_model::MediaItem::ndi(
            sp_model::Uuid::new_v4(),
            "Camera".to_owned(),
            sp_model::NdiMedia { source: Some("Studio (Camera 1)".to_owned()), muted: false },
        );
        assert_eq!(media(&camera), Up::Video, "a camera or an NDI source is never nothing");
    }

    #[test]
    fn a_prop_a_message_and_the_stage_message_each_count() {
        let mut state = crate::home::HomeState::default();
        assert!(overlays(&state).is_empty());
        state.props_live.push((crate::props::Prop::new("Logo".to_owned()), std::time::Instant::now()));
        assert_eq!(overlays(&state), these(&[Up::Prop]));
        let message = crate::messages::Message::new("Welcome".to_owned());
        state.message_live = Some((message, std::time::Instant::now()));
        state.stage_message_live = true;
        assert_eq!(overlays(&state), these(&[Up::Prop, Up::Message, Up::StageMessage]));
    }

    #[test]
    fn every_kind_up_is_counted_and_after_the_windows_clear_all_nothing_is() {
        use sp_engine::{Command, Show, SlideRef};
        let song = sp_model::parse_song_text("Hill Road", "[Verse 1]\nMorning light on the hill\n");
        let mut show = Show::new(vec![std::sync::Arc::new(song)]);
        show.add_media(sp_model::MediaItem::new("Blue".to_owned(), "Blue.png".into()));
        let mut state = crate::home::HomeState::default();
        // Nothing up: nothing, whatever kind the presentation is.
        assert!(of(&show, |_| "song", Some(&state), false, false).is_empty());
        show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        show.apply(Command::ShowMedia(0));
        state.props_live.push((crate::props::Prop::new("Logo".to_owned()), std::time::Instant::now()));
        state.message_live = Some((crate::messages::Message::new("Welcome".to_owned()), std::time::Instant::now()));
        state.stage_message_live = true;
        let all = of(&show, |_| "song", Some(&state), true, true);
        assert_eq!(
            all.kinds().collect::<Vec<_>>(),
            [Up::Song, Up::Picture, Up::Announcement, Up::Prop, Up::Message, Up::StageMessage, Up::WebPage]
        );
        // The same slide is a Bible verse in the Bible's slot, captions in VoxLive's.
        assert!(of(&show, |_| "passage", None, false, false).has(Up::Verse));
        assert!(of(&show, |_| "voxlive", None, false, false).has(Up::Captions));
        // The output switched off: what is up still counts.
        show.apply(Command::SetOutputEnabled(false));
        assert!(of(&show, |_| "song", Some(&state), false, false).has(Up::Song));
        // Clear the slide: the picture stays, and says so.
        show.apply(Command::Clear(sp_engine::Layer::Slides));
        assert_eq!(of(&show, |_| "song", None, false, false), OnScreen::NOTHING.with(Up::Picture));
        // The window's Clear All takes off what it puts up (the slide, the media, the props, the
        // messages, the stage message; the announcement and the pages it sends with them go
        // with it): nothing is on screen.
        assert!(crate::clear_overlays(&mut state, &Command::ClearAll));
        show.apply(Command::ClearAll);
        assert!(of(&show, |_| "song", Some(&state), false, false).is_empty());
    }

    #[test]
    fn from_the_screens_pages_only_one_going_out_counts_never_one_ahead_nor_the_stage_layouts_own() {
        use crate::screens::{Output, Screen};
        let show = sp_engine::Show::new(Vec::new());
        let mut state = crate::home::HomeState::default();
        // An audience screen and a stage screen going out; the stage layout has a page of its
        // own, which the stage screen shows whatever is on the audience's.
        let mut layout = crate::stage::new_layout("Stage".to_owned());
        layout.objects.push(sp_model::Object::web("https://example.com/stage-clock".to_owned()));
        state.stage_layouts = vec![layout];
        state.screens =
            vec![Screen::new("Main".to_owned(), Output::Window), Screen::stage("Stage".to_owned(), Output::Window)];
        // A prop with a page, loaded ahead for the operator, not shown.
        let mut prop = crate::props::Prop::new("Notices".to_owned());
        prop.slide.objects.push(sp_model::Object::web("https://example.com/notices".to_owned()));
        state.props.push(prop.clone());
        // The pages the screens have, as the window asks for them (`App::sync_web_pages`), and
        // what that says is on screen, as `App::on_screen` reads them.
        let wanted =
            |state: &crate::home::HomeState| crate::web_pages_wanted(false, &show, None, 0, Some(state), None).0;
        let up = |wanted: &[crate::WantedWeb], state: &crate::home::HomeState| {
            web_pages(wanted.iter().map(|(key, .., live)| (key.as_str(), *live)), Some(state))
        };
        let pages = wanted(&state);
        let live = |url: &str| pages.iter().find(|(_, at, ..)| at == url).map(|(.., live)| *live);
        assert_eq!(live("https://example.com/stage-clock"), Some(true), "{pages:?}");
        assert_eq!(live("https://example.com/notices"), Some(false), "{pages:?}");
        assert!(!up(&pages, &state), "the stage layout's own page, and one ahead, aren't on screen");
        // The prop shown: its page goes out to the audience screen, and is on screen.
        state.props_live.push((prop, std::time::Instant::now()));
        let pages = wanted(&state);
        assert!(up(&pages, &state), "{pages:?}");
        // And Clear All takes it off, as it takes the prop; the stage's page stays.
        assert!(crate::clear_overlays(&mut state, &sp_engine::Command::ClearAll));
        let pages = wanted(&state);
        assert!(pages.iter().any(|(.., live)| *live), "the stage's page goes on");
        assert!(!up(&pages, &state));
    }

    #[test]
    fn only_a_page_going_out_counts_never_one_loaded_ahead_nor_the_stage_layouts_own() {
        let stage = vec!["https://clock.example.org 1920x1080".to_owned()];
        // Loaded ahead for the next slide: not on the screens.
        assert!(!web_page([("https://example.org 1920x1080", false)].into_iter(), &stage));
        // On the screens with the slide, or a prop or an announcement.
        assert!(web_page([("https://example.org 1920x1080", true)].into_iter(), &stage));
        // The stage layout's own, which Clear All leaves, as it leaves the stage's clock.
        assert!(!web_page([("https://clock.example.org 1920x1080", true)].into_iter(), &stage));
        assert!(!web_page(std::iter::empty(), &stage));
    }

    #[test]
    fn the_screens_are_empty_between_two_songs_and_a_service_still_runs() {
        let began = Instant::now();
        let at = |minutes: u64| began + Duration::from_secs(minutes * 60);
        let mut last = LastUp::default();
        last.note(false, at(0));
        assert!(!last.lately(at(0)), "nothing has been shown");
        last.note(true, at(1));
        assert!(last.lately(at(60)), "it is still up");
        // Up until the pass that finds it gone, however long ago the pass before was.
        last.note(false, at(60));
        last.note(false, at(65));
        assert!(last.lately(at(69)) && !last.lately(at(70)));
    }
}
