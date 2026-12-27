//! Filling in linked text: each text box linked to something (the time, a timer, the song's
//! title…) shows its value now in place of its words, on the screens and in the preview. The
//! slide, prop, theme and stage editors all link boxes the same way, with the same settings,
//! and every one is filled in here.

use std::borrow::Cow;
use std::collections::HashSet;
use std::time::Instant;

use sp_model::{
    BIBLE_TEMPLATE, Role, Slide, StageWords, TextLink, Theme, ThemeTemplate, TimerFormat, Uuid, ValueLinks,
};

use crate::timers::{self, Timer};

/// What linked text can show, as it is now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Values<'a> {
    pub timers: &'a [Timer],
    /// What the live values hold now, for boxes with fields (`None` before any is set).
    pub live_values: Option<&'a crate::live_values::Snapshot>,
    pub clock: crate::clock::Reading,
    pub title: Option<&'a str>,
    pub group: Option<&'a str>,
    pub next: Option<&'a Slide>,
    pub stage_message: Option<&'a str>,
    pub copyright: Option<&'a str>,
}

/// The timer a link to a timer shows: the one it names, running or not, or (`None`) the first
/// one that is running: one somebody started, not one that counts because it is its day.
pub fn timer_for(timers: &[Timer], id: Option<Uuid>) -> Option<&Timer> {
    match id {
        Some(id) => timers.iter().find(|timer| timer.id == id),
        None => timers.iter().find(|timer| timer.running() && !timer.by_clock()),
    }
}

/// What a linked timer shows, if there is such a timer (for the first one running, while one is).
pub fn timer_value(id: Option<Uuid>, format: TimerFormat, timers: &[Timer]) -> Option<String> {
    let timer = timer_for(timers, id)?;
    Some(timers::format_timer(timer.value(Instant::now(), timers::seconds_into_day()), format))
}

/// The language words on a slide are in, by their role, for what shows a slide's words in
/// another box (the stage's words now, a box showing the next slide): the main words (with a
/// passage's reference, and words with no role, which the main box takes), the translation
/// (with its reference), or words in a box of a theme's own (a third Bible's, say). Shown apart,
/// they go in this order, top first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Language {
    Main,
    Translation,
    Other,
}

pub fn language_of(role: Option<&Role>) -> Language {
    match role.map(|role| role.0.as_str()) {
        None | Some("primary" | "reference") => Language::Main,
        Some("translation" | "translation-reference") => Language::Translation,
        Some(_) => Language::Other,
    }
}

/// Whether words in this language show, set to `words`.
pub fn shows_language(words: StageWords, language: Language) -> bool {
    match words {
        StageWords::All => true,
        StageWords::Main => language == Language::Main,
        StageWords::Translation => language == Language::Translation,
    }
}

/// Which of a slide's words show, set to `songs` for a song's slide and `bible` for a passage's.
pub fn words_chosen(slide: &Slide, songs: StageWords, bible: StageWords) -> StageWords {
    if slide.template == Some(BIBLE_TEMPLATE) { bible } else { songs }
}

/// The first `lines` lines of some words, or all of them for 0.
pub fn first_lines(text: &str, lines: u8) -> String {
    if lines == 0 {
        return text.to_owned();
    }
    text.lines().take(usize::from(lines)).collect::<Vec<_>>().join("\n")
}

/// What a link shows now, on a slide.
pub fn value(link: TextLink, slide: &Slide, values: &Values) -> String {
    let owned = |text: Option<&str>| text.unwrap_or("").to_owned();
    match link {
        TextLink::Clock { format } => values.clock.text(format),
        TextLink::Date => jiff::ZonedDateTime::now().strftime("%A, %-d %B %Y").to_string(),
        TextLink::Timer { id, format } => timer_value(id, format, values.timers).unwrap_or_default(),
        // A box's fields are filled in its own words ([`fill_object`]).
        TextLink::Fields => String::new(),
        TextLink::SongTitle => owned(values.title),
        TextLink::Group => owned(values.group),
        TextLink::SlideLabel => owned(slide.label.as_deref()),
        // A box showing a timer on the next slide says its time, as it will there. Its words in
        // the slide's order, those of the languages the box is set to.
        TextLink::NextSlide { songs, bible } => values.next.map_or_else(String::new, |next| {
            let chosen = words_chosen(next, songs, bible);
            readouts_now(next, values)
                .texts()
                .into_iter()
                .filter(|(role, text)| !text.trim().is_empty() && shows_language(chosen, language_of(role.as_ref())))
                .map(|(_, text)| text)
                .collect::<Vec<_>>()
                .join("\n")
        }),
        TextLink::Notes { lines } => first_lines(slide.notes.as_deref().unwrap_or(""), lines),
        TextLink::StageMessage => owned(values.stage_message),
        TextLink::Copyright => owned(values.copyright),
    }
}

/// The slide with each linked text box showing its value now, and each object that follows
/// live values ([`ValueLinks`]) as they say. A slide with no links is handed back as it is.
pub fn fill<'s>(slide: &'s Slide, values: &Values) -> Cow<'s, Slide> {
    if !slide.objects.iter().any(|object| object.link.is_some() || object.value_links.is_some()) {
        return Cow::Borrowed(slide);
    }
    let mut filled = slide.clone();
    for object in &mut filled.objects {
        fill_object(object, slide, values);
    }
    Cow::Owned(filled)
}

/// Fills in one linked box on `slide`: what its link shows now, or, for a box with live value
/// fields, each field in its words, keeping the words around them and how each is styled.
pub fn fill_object(object: &mut sp_model::Object, slide: &Slide, values: &Values) {
    match object.link {
        Some(TextLink::Fields) => {
            let sp_model::ObjectKind::Text { text, spans, paragraphs, .. } = &mut object.kind else { return };
            // From the last field back, so each field's place is still where it was found.
            for field in crate::live_values::fields(text).iter().rev() {
                let shown = crate::live_values::field_text(field, values.live_values);
                sp_model::edit_text(text, spans, paragraphs, field.start, field.end, &shown);
            }
        }
        Some(link) => object.set_text(&value(link, slide, values)),
        None => {}
    }
    if let Some(links) = object.value_links.take() {
        follow_values(object, &links, values.live_values);
        object.value_links = Some(links);
    }
}

/// The words of a slide's text boxes as the screens show them with these live values, for
/// `status`: a box's fields filled, and a box that "show when" hides left out. `None` when the
/// slide follows no live value.
pub fn shown_words(slide: &Slide, live: &crate::live_values::Snapshot) -> Option<Vec<String>> {
    let follows = |object: &sp_model::Object| object.link == Some(TextLink::Fields) || object.value_links.is_some();
    if !slide.objects.iter().any(follows) {
        return None;
    }
    let words = slide
        .objects
        .iter()
        .filter(|object| shows(object, live))
        .filter_map(|object| {
            let text = object.as_text()?;
            Some(match object.link {
                Some(TextLink::Fields) => crate::live_values::fill_words(text, Some(live)),
                _ => text.to_owned(),
            })
        })
        .collect();
    Some(words)
}

/// The pictures live values put on a slide, by what each value names (a name in Images or an
/// address), as the screens show them: `None` for a slide with no picture that follows one.
pub fn shown_pictures(slide: &Slide, live: &crate::live_values::Snapshot) -> Option<Vec<String>> {
    let path = |object: &sp_model::Object| object.value_links.as_ref().and_then(|links| links.picture.clone());
    if !slide.objects.iter().any(|object| path(object).is_some()) {
        return None;
    }
    let shown = slide
        .objects
        .iter()
        .filter(|object| shows(object, live))
        .filter_map(|object| live.picture(&path(object)?).map(|(key, _)| key))
        .filter_map(|key| key.strip_prefix("live-value:").map(str::to_owned))
        .collect();
    Some(shown)
}

/// Whether an object is shown: not hidden, and what its "show when" names holds something.
fn shows(object: &sp_model::Object, live: &crate::live_values::Snapshot) -> bool {
    !object.hidden
        && object.value_links.as_ref().and_then(|links| links.show_when.as_deref()).is_none_or(|path| live.holds(path))
}

/// Puts on an object what its live value links say, for one drawing:
/// - **show when:** hidden unless what it names holds something;
/// - **picture:** a picture shows its value's picture, under the name the drawing finds it by
///   (put in place now, should the drawing's cache have let it go); hidden while there is none,
///   it is still coming or it can't be had, as no file of that name exists to draw;
/// - **fill:** a shape is drawn to its share of its width, from its left (its right when
///   flipped), and not at all at 0. One placed by the theme (no place of its own) is drawn whole.
fn follow_values(object: &mut sp_model::Object, links: &ValueLinks, live: Option<&crate::live_values::Snapshot>) {
    if let Some(path) = &links.show_when
        && !live.is_some_and(|live| live.holds(path))
    {
        object.hidden = true;
    }
    if let Some(path) = &links.picture
        && let sp_model::ObjectKind::Image { file, .. } = &mut object.kind
    {
        match live.and_then(|live| live.picture(path)) {
            Some((key, picture)) => {
                sp_render::show_picture_if_gone(&key, picture);
                *file = key;
            }
            None => object.hidden = true,
        }
    }
    if let Some(fill) = &links.fill
        && matches!(object.kind, sp_model::ObjectKind::Shape { .. })
    {
        let share = live.map_or(0.0, |live| live.fraction(fill));
        match object.frame.as_mut() {
            Some(frame) if share > 0.0 => {
                let drawn = frame.w * share;
                if object.flip_h {
                    frame.x += frame.w - drawn;
                }
                frame.w = drawn;
            }
            Some(_) => object.hidden = true,
            None => {}
        }
    }
}

/// Whether an object of a theme's layout follows something the drawing fills in: linked text
/// (a clock, the song's title, a box's live value fields), or live values (`value_links`).
fn layout_follows(object: &sp_model::Object) -> bool {
    !object.hidden && (object.is_linked_text() || object.value_links.is_some())
}

/// Fills in the slide's theme layout for this slide, as the slide's own objects are
/// ([`fill_object`]): its linked text (a clock, the song's title, a timer, a box's live value
/// fields) and its objects that follow live values (a picture, a bar, show when), leaving them
/// in the layout's drawing order: the screens draw those objects as they are here
/// (`Slide::layout_filled`).
pub fn fill_layout(slide: &mut Slide, theme: &Theme, values: &Values) {
    if !theme.all_templates().any(layout_has_links) {
        slide.layout_filled.clear();
        return;
    }
    let filled: Vec<sp_model::Object> = theme
        .template_for(slide)
        .into_iter()
        .flat_map(|template| &template.objects)
        .filter(|object| layout_follows(object))
        .map(|object| {
            let mut filled = object.clone();
            fill_object(&mut filled, slide, values);
            filled
        })
        .collect();
    slide.layout_filled = filled;
}

fn layout_has_links(template: &ThemeTemplate) -> bool {
    template.objects.iter().any(layout_follows)
}

/// True when the slide's theme layout has linked text to fill in.
pub fn layout_links(slide: &Slide, theme: &Theme) -> bool {
    theme.all_templates().any(layout_has_links) && theme.template_for(slide).is_some_and(layout_has_links)
}

/// True when the slide's theme layout (in that version of the theme, if it has one) has linked
/// text that changes as time passes, as [`ticks`] says of a slide's own.
pub fn layout_ticks(slide: &Slide, theme: &Theme, version: Option<Uuid>, next: Option<&Slide>) -> bool {
    let ticking = |template: &ThemeTemplate| {
        template.objects.iter().any(|object| !object.hidden && object.is_linked_text() && link_ticks(object.link, next))
    };
    theme.all_templates().any(layout_has_links)
        && version
            .and_then(|version| theme.version_template_for(slide, version))
            .or_else(|| theme.template_for(slide))
            .is_some_and(ticking)
}

/// The slide with each box linked to a timer showing its time now, in the box's format, as the
/// screens show it (nothing for a timer that no longer exists), in place of the words it keeps
/// (`[Timer: name]` in an older box), and each box with live value fields showing them: for a
/// slide's words drawn in another box (the stage's words on screen now and next, a box showing
/// the next slide). Other links keep their words.
fn readouts_now<'s>(slide: &'s Slide, values: &Values) -> Cow<'s, Slide> {
    let readout = |object: &sp_model::Object| matches!(object.link, Some(TextLink::Timer { .. } | TextLink::Fields));
    if !slide.objects.iter().any(readout) {
        return Cow::Borrowed(slide);
    }
    let mut filled = slide.clone();
    for object in filled.objects.iter_mut().filter(|object| readout(object)) {
        fill_object(object, slide, values);
    }
    Cow::Owned(filled)
}

/// Whether a link changes as time passes: the time, a timer, or the next slide (`next`) where
/// a box on it shows a timer.
fn link_ticks(link: Option<TextLink>, next: Option<&Slide>) -> bool {
    match link {
        Some(TextLink::NextSlide { .. }) => next.is_some_and(shows_a_timer),
        Some(link) => link.ticks(),
        None => false,
    }
}

/// True when a slide has linked text that changes as time passes: the time, a timer, or the
/// next slide (`next`) where a box on it shows a timer.
pub fn ticks(slide: &Slide, next: Option<&Slide>) -> bool {
    slide.objects.iter().any(|object| link_ticks(object.link, next))
}

/// The words stored in a linked box before it is filled in: `[Clock]`, `[Timer]`. A box linked
/// to a timer draws a time and never the timer's name, so its words don't name it either (a box
/// linked before may keep `[Timer: name]`, which nothing draws: see [`at_rest`]).
pub fn placeholder(link: TextLink) -> String {
    format!("[{}]", link.name())
}

/// True when the object shows one of the live values that changed (by
/// [`sp_model::values::name_key`]): in a box's fields, in the words it takes from the next slide,
/// or through its live value links (its picture, how full it is, whether it shows).
pub fn value_changes(object: &sp_model::Object, next: Option<&Slide>, changed: &HashSet<String>) -> bool {
    if object.hidden || object.opacity <= 0.0 {
        return false;
    }
    let follows = |links: &ValueLinks| {
        links.paths().any(|path| {
            sp_model::values::parse_path(path)
                .is_ok_and(|path| changed.contains(&sp_model::values::name_key(path.name)))
        })
    };
    if object.value_links.as_deref().is_some_and(follows) {
        return true;
    }
    if !object.is_linked_text() {
        return false;
    }
    match object.link {
        Some(TextLink::Fields) => reads_values(object, changed),
        Some(TextLink::NextSlide { songs, bible }) => {
            next.is_some_and(|next| words_value_changes(next, songs, bible, changed))
        }
        _ => false,
    }
}

/// Whether a box with fields shows one of these values.
fn reads_values(object: &sp_model::Object, changed: &HashSet<String>) -> bool {
    object.as_text().is_some_and(|words| crate::live_values::reads_any(words, changed))
}

/// Whether the words of a slide, drawn in another box in the chosen languages, show one of the
/// live values that changed.
pub fn words_value_changes(slide: &Slide, songs: StageWords, bible: StageWords, changed: &HashSet<String>) -> bool {
    let chosen = words_chosen(slide, songs, bible);
    slide.objects.iter().any(|object| {
        matches!(object.link, Some(TextLink::Fields))
            && reads_values(object, changed)
            && shows_language(chosen, language_of(object.role.as_ref()))
    })
}

/// What a box linked to a timer shows where nothing is live (a slide's picture, the slides'
/// words, the phone page's pictures): the time the timer starts from
/// ([`Timer::start_value`]), in the box's format; `[Timer]` when the timer no longer exists (or,
/// for the first one running, while none is).
pub fn timer_at_rest(id: Option<Uuid>, format: TimerFormat, timers: &[Timer]) -> String {
    timer_for(timers, id).map_or_else(
        || placeholder(TextLink::Timer { id, format }),
        |timer| timers::format_timer(timer.start_value(timers::seconds_into_day()), format),
    )
}

/// True when a box on the slide shows a timer.
pub fn shows_a_timer(slide: &Slide) -> bool {
    slide.objects.iter().any(|object| matches!(object.link, Some(TextLink::Timer { .. })))
}

/// The slide as a picture of it that is not kept up to date draws it: each box linked to a timer
/// showing [`timer_at_rest`] in place of its own words, which an older box has as
/// `[Timer: name]`. Other links keep their words. A slide with no box linked to a timer is
/// handed back as it is.
pub fn at_rest<'s>(slide: &'s Slide, timers: &[Timer]) -> Cow<'s, Slide> {
    if !shows_a_timer(slide) {
        return Cow::Borrowed(slide);
    }
    let mut still = slide.clone();
    for object in &mut still.objects {
        if let Some(TextLink::Timer { id, format }) = object.link {
            object.set_text(&timer_at_rest(id, format, timers));
        }
    }
    Cow::Owned(still)
}

/// A number that changes when what [`at_rest`] shows may: a timer made, deleted or set to count
/// another way. Starting, stopping and the time passing leave it as it is.
pub fn timers_said(timers: &[Timer]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for timer in timers {
        (timer.id, timer.kind, timer.allow_overrun).hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sp_model::{Object, Role};

    #[test]
    fn a_box_with_fields_shows_live_values_where_its_words_say() {
        let mut store = crate::live_values::LiveValues::default();
        let mut entry = crate::live_values::Entry::new("fundraiser".to_owned());
        crate::live_values::options(&mut entry, &["kind=record".to_owned(), "prefix=$".to_owned()], false).unwrap();
        store.entries.push(entry);
        store.entries.push(crate::live_values::Entry::new("note".to_owned()));
        let document = r#"{"fundraiser": {"raised": 15200, "goal": 50000}, "note": "{fundraiser.raised}"}"#;
        store.set_document(document, 1).unwrap();
        let shown = store.refresh(Instant::now(), 1, crate::i18n::Language::English).shown.unwrap();
        let mut raised = Object::text(Role::primary(), "Raised {fundraiser.raised:money} of {fundraiser.goal:money}");
        raised.link = Some(TextLink::Fields);
        // The words around a field keep their style: "Raised" bold.
        if let sp_model::ObjectKind::Text { spans, .. } = &mut raised.kind {
            let bold = sp_model::SpanStyle { weight: Some(700), ..Default::default() };
            spans.push(sp_model::TextSpan::new(0, 6, bold));
        }
        let mut note = Object::text(Role::primary(), "Note: {note}");
        note.link = Some(TextLink::Fields);
        let plain = Object::text(Role::primary(), "{fundraiser.raised}");
        let slide = Slide::new(vec![raised, note, plain]);
        let values = Values { live_values: Some(&shown), ..Values::default() };
        let filled = fill(&slide, &values);
        assert_eq!(filled.objects[0].as_text(), Some("Raised $15,200 of $50,000"));
        if let sp_model::ObjectKind::Text { spans, .. } = &filled.objects[0].kind {
            assert_eq!((spans[0].start, spans[0].end), (0, 6), "{spans:?}");
        }
        assert_eq!(filled.objects[1].as_text(), Some("Note: {fundraiser.raised}"), "filled once, never again");
        assert_eq!(filled.objects[2].as_text(), Some("{fundraiser.raised}"), "a box without the link keeps its words");
        assert!(!ticks(&slide, None), "a change of a value has its own drawing");
        // Saved and read back, the link is the same.
        let read: Slide = serde_json::from_str(&serde_json::to_string(&slide).unwrap()).unwrap();
        assert_eq!(read, slide);
        // Shown by a box with the next slide's words, and on a stage layout.
        let next = Slide::new(vec![linked(TextLink::NEXT_SLIDE)]);
        let with_next = Values { next: Some(&slide), ..values };
        let words = fill(&next, &with_next).objects[0].as_text().unwrap().to_owned();
        assert!(words.starts_with("Raised $15,200 of $50,000\nNote: {fundraiser.raised}"), "{words}");
        let changed = HashSet::from([sp_model::values::name_key("Fundraiser")]);
        assert!(value_changes(&next.objects[0], Some(&slide), &changed));
        assert!(value_changes(&slide.objects[0], None, &changed));
        assert!(!value_changes(&slide.objects[1], None, &changed), "the note shows another value");
        assert!(!value_changes(&slide.objects[2], None, &changed), "nor does a box without the link");
        let mut layout = crate::stage::builtin_layouts().remove(0);
        layout.objects = vec![slide.objects[0].clone()];
        layout.boxes.clear();
        let overlay = crate::output::Overlay { live_values: shown.clone(), ..Default::default() };
        let stage = crate::stage::slide(None, None, &overlay, &crate::stage::About::default(), &layout);
        assert_eq!(stage.objects[0].as_text(), Some("Raised $15,200 of $50,000"));
    }

    /// Every picture is there at once.
    struct AllThere;

    impl crate::live_values::Pictures for AllThere {
        fn picture(&self, _: &sp_model::PictureRef) -> crate::live_values::PictureNow {
            crate::live_values::PictureNow::Ready(sp_render::Picture::from_rgba(1, 1, vec![255; 4]).unwrap())
        }
    }

    /// A progress bar drawn to its share, a round photo showing a value's picture, and boxes
    /// shown only while a value holds something; each drawn again when what it follows changes.
    #[test]
    fn objects_follow_live_values_pictures_shares_and_show_when() {
        let mut store = crate::live_values::LiveValues::default();
        for (name, settings) in
            [("fundraiser", &["kind=record"][..]), ("testimonial", &["kind=record", "pictures=photo"]), ("banner", &[])]
        {
            let mut entry = crate::live_values::Entry::new(name.to_owned());
            let settings: Vec<String> = settings.iter().map(|s| (*s).to_owned()).collect();
            crate::live_values::options(&mut entry, &settings, false).unwrap();
            store.entries.push(entry);
        }
        store.set_pictures(std::sync::Arc::new(AllThere));
        let document = r#"{"fundraiser": {"raised": 15200, "goal": 50000},
                           "testimonial": {"name": "Ann", "photo": "https://example.org/ann.jpg"}}"#;
        store.set_document(document, 1).unwrap();
        let shown = store.refresh(Instant::now(), 1, crate::i18n::Language::English).shown.unwrap();
        let links = |change: &dyn Fn(&mut ValueLinks)| {
            let mut links = ValueLinks::default();
            change(&mut links);
            Some(Box::new(links))
        };
        let mut bar = Object::shape(sp_model::Shape::Rectangle);
        bar.value_links = links(&|links| links.fill = sp_model::FillLink::parse("fundraiser.raised / fundraiser.goal"));
        let flipped = Object { flip_h: true, ..bar.clone() };
        let mut photo = Object::image("placeholder.png".to_owned(), "Photo".to_owned(), 100, 100);
        photo.value_links = links(&|links| links.picture = Some("testimonial.photo".to_owned()));
        let mut no_photo = photo.clone();
        no_photo.value_links = links(&|links| links.picture = Some("testimonial.other".to_owned()));
        let mut banner = Object::text(Role::primary(), "Breaking news");
        banner.value_links = links(&|links| links.show_when = Some("banner".to_owned()));
        let mut name = Object::text(Role::primary(), "{testimonial.name}");
        name.link = Some(TextLink::Fields);
        name.value_links = links(&|links| links.show_when = Some("testimonial.name".to_owned()));
        let slide = Slide::new(vec![bar, flipped, photo, no_photo, banner, name]);
        let values = Values { live_values: Some(&shown), ..Values::default() };
        let filled = fill(&slide, &values);
        let frame = |at: usize| filled.objects[at].frame.unwrap();
        assert!((frame(0).w - 600.0 * 0.304).abs() < 0.01 && frame(0).x == 660.0, "{:?}", frame(0));
        assert!((frame(1).x + frame(1).w - 1260.0).abs() < 0.01, "a flipped bar fills from its right");
        let sp_model::ObjectKind::Image { file, .. } = &filled.objects[2].kind else { panic!() };
        assert_eq!(file, "live-value:https://example.org/ann.jpg");
        assert!(!filled.objects[2].hidden);
        assert!(filled.objects[3].hidden, "no picture there: hidden, never a file that isn't there");
        assert!(filled.objects[4].hidden, "the banner value holds nothing");
        assert!(!filled.objects[5].hidden);
        assert_eq!(filled.objects[5].as_text(), Some("Ann"));
        assert_eq!(shown_words(&slide, &shown), Some(vec!["Ann".to_owned()]));
        // Drawn again when what each follows changes, and only then.
        let changed = |name: &str| HashSet::from([sp_model::values::name_key(name)]);
        assert!(value_changes(&slide.objects[0], None, &changed("Fundraiser")));
        assert!(!value_changes(&slide.objects[2], None, &changed("fundraiser")));
        assert!(value_changes(&slide.objects[2], None, &changed("testimonial")));
        assert!(value_changes(&slide.objects[4], None, &changed("banner")));
        // Saved and read back, the links are the same; a build from before them reads the rest.
        let saved = serde_json::to_string(&slide).unwrap();
        assert_eq!(serde_json::from_str::<Slide>(&saved).unwrap(), slide);
        assert!(
            saved.contains(r#""value_links":{"fill":{"value":"fundraiser.raised","out_of":"fundraiser.goal"}}"#),
            "{saved}"
        );
        // With nothing set, a bar isn't drawn and a photo isn't either.
        let empty = crate::live_values::Snapshot::default();
        let bare = fill(&slide, &Values { live_values: Some(&empty), ..Values::default() });
        assert!(bare.objects[0].hidden && bare.objects[2].hidden && bare.objects[5].hidden);
    }

    /// The fundraiser example (docs/examples/fundraiser) reads with its links and shows its
    /// feed: the totals' words, the bar's share, the testimonial (no photo here, so without
    /// one), and the prayer need.
    #[test]
    fn the_fundraiser_example_reads_and_shows_its_feed() {
        let song = sp_model::from_json(include_str!("../../../docs/examples/fundraiser/Fundraiser.sppres")).unwrap();
        let mut store = crate::live_values::LiveValues::default();
        let values: [(&str, &[&str]); 3] = [
            ("fundraiser", &["kind=record", "prefix=$"]),
            ("testimonial", &["kind=record", "pictures=photo"]),
            ("needs", &["kind=list", "every=8"]),
        ];
        for (name, settings) in values {
            let mut entry = crate::live_values::Entry::new(name.to_owned());
            let settings: Vec<String> = settings.iter().map(|s| (*s).to_owned()).collect();
            crate::live_values::options(&mut entry, &settings, false).unwrap();
            store.entries.push(entry);
        }
        store.set_document(include_str!("../../../docs/examples/fundraiser/feed.json"), 1).unwrap();
        let shown = store.refresh(Instant::now(), 1, crate::i18n::Language::English).shown.unwrap();
        let values = Values { live_values: Some(&shown), ..Values::default() };
        let (_, lower_third) = song.slide(0).unwrap();
        let filled = fill(lower_third, &values);
        let object = |name: &str| filled.objects.iter().find(|object| object.name == name).unwrap();
        assert_eq!(object("Total").as_text(), Some("$15,200 raised of $50,000"));
        assert_eq!(object("Percent").as_text(), Some("30% of the way there"));
        assert!((object("Progress").frame.unwrap().w - 1080.0 * 0.304).abs() < 0.01);
        assert_eq!(object("Name").as_text(), Some("Ann"));
        assert!(!object("Name").hidden && object("Photo").hidden, "no picture called ann.png here");
        assert_eq!(object("Photo").kind.image_mask().map(|(mask, _)| mask), Some(sp_model::ImageMask::Circle));
        let (_, prayer) = song.slide(1).unwrap();
        let filled = fill(prayer, &values);
        assert_eq!(filled.objects[2].as_text(), Some("Healing for Sam after his operation"));
        assert_eq!(
            shown_words(prayer, &shown),
            Some(vec!["Please pray for".to_owned(), "Healing for Sam after his operation".to_owned()])
        );
    }

    #[test]
    fn old_slide_clocks_keep_their_display_and_round_trip() {
        let old = r#"{
            "id": "00000000-0000-0000-0000-000000000001",
            "name": "Clock",
            "kind": "text",
            "text": "[Clock]",
            "link": { "to": "clock" }
        }"#;
        let object: Object = serde_json::from_str(old).unwrap();
        assert_eq!(object.link, Some(TextLink::Clock { format: None }));
        let slide = Slide::new(vec![object]);
        let time = jiff::civil::time(15, 4, 5, 0);
        let values = Values { clock: crate::clock::Reading { time, twelve: false }, ..Default::default() };
        assert_eq!(fill(&slide, &values).objects[0].as_text(), Some("3:04"));
        let read: Slide = serde_json::from_str(&serde_json::to_string(&slide).unwrap()).unwrap();
        assert_eq!(read, slide);
        assert_eq!(fill(&read, &values).objects[0].as_text(), Some("3:04"));
    }

    /// A box set to the first timer running never takes one that counts only because it is its
    /// day; one that names it shows it.
    #[test]
    fn the_first_timer_running_is_one_somebody_started() {
        let mut timer: Timer = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(1), "name": "Service", "days": ["sun"],
            "kind": {"type": "countdown_to", "hour": 10, "minute": 0, "second": 0},
        }))
        .unwrap();
        let now = Instant::now();
        let sunday = jiff::civil::date(2026, 12, 20).at(9, 0, 0, 0);
        timers::keep_days(std::slice::from_mut(&mut timer), now, || sunday);
        let mut timers = [timer, Timer::new("Sermon".to_owned())];
        assert!(timers[0].running() && timer_for(&timers, None).is_none());
        assert!(timer_for(&timers, Some(timers[0].id)).is_some());
        timers[1].start(now);
        assert_eq!(timer_for(&timers, None).map(|timer| timer.name.as_str()), Some("Sermon"));
        timers[0].start(now);
        assert_eq!(timer_for(&timers, None).map(|timer| timer.name.as_str()), Some("Service"), "started by hand");
    }

    #[test]
    fn linked_boxes_show_their_values_and_others_keep_their_words() {
        let mut timer = Timer::new("Sermon".to_owned());
        timer.start(Instant::now());
        let mut clock = Object::text(Role::primary(), "[Clock]");
        clock.link = Some(TextLink::CLOCK);
        let mut countdown = Object::text(Role::translation(), "[Timer]");
        countdown.link = Some(TextLink::Timer { id: Some(timer.id), format: TimerFormat::Automatic });
        let mut title = Object::text(Role("title".to_owned()), "[Song Title]");
        title.link = Some(TextLink::SongTitle);
        let plain = Object::text(Role("words".to_owned()), "Welcome");
        let slide = Slide::new(vec![clock, countdown, title, plain]);
        let timers = [timer];
        let values = Values { timers: &timers, title: Some("Amazing Grace"), ..Values::default() };
        let filled = fill(&slide, &values);
        let words: Vec<&str> = filled.objects.iter().filter_map(|o| o.as_text()).collect();
        assert!(words[0].contains(':') && !words[0].contains('['), "{}", words[0]);
        assert!(words[1] == "05:00" || words[1] == "04:59", "minutes and seconds under an hour: {}", words[1]);
        assert_eq!(&words[2..], ["Amazing Grace", "Welcome"]);
        assert!(ticks(&slide, None));
        // A slide with no links is not copied.
        let unlinked = Slide::new(vec![Object::text(Role::primary(), "Hi")]);
        assert!(matches!(fill(&unlinked, &values), Cow::Borrowed(_)));
        assert!(!ticks(&unlinked, None));
        // A new box linked to a timer keeps words that don't name it.
        assert_eq!(
            placeholder(TextLink::Timer { id: Some(sp_model::Uuid::nil()), format: TimerFormat::Automatic }),
            "[Timer]"
        );
        assert_eq!(placeholder(TextLink::FIRST_TIMER), "[Timer]");
        assert_eq!(placeholder(TextLink::CLOCK), "[Clock]");
    }

    /// A box linked to a timer, with the words a box linked before this change kept: the
    /// timer's name.
    fn timer_box(id: sp_model::Uuid, format: TimerFormat) -> Object {
        let mut object = Object::text(Role::primary(), "[Timer: Sermon]");
        object.link = Some(TextLink::Timer { id: Some(id), format });
        object
    }

    #[test]
    fn a_picture_of_a_slide_shows_the_time_a_timer_starts_from_and_never_its_name() {
        let mut sermon = Timer::new("Sermon".to_owned());
        sermon.kind = timers::Kind::Countdown { seconds: 5 * 60 };
        let mut service = Timer::new("Service".to_owned());
        service.kind = timers::Kind::Countdown { seconds: 3909 };
        let mut walk_in = Timer::new("Walk-in".to_owned());
        walk_in.kind = timers::Kind::Elapsed { start: 90, end: None };
        let mut clock = Object::text(Role("clock".to_owned()), "[Clock]");
        clock.link = Some(TextLink::CLOCK);
        let gone = sp_model::Uuid::new_v4();
        let slide = Slide::new(vec![
            timer_box(sermon.id, TimerFormat::Automatic),
            timer_box(service.id, TimerFormat::Automatic),
            timer_box(service.id, TimerFormat::HoursMinutesSeconds),
            timer_box(service.id, TimerFormat::MinutesOnly),
            timer_box(walk_in.id, TimerFormat::SecondsOnly),
            timer_box(gone, TimerFormat::Automatic),
            clock,
            Object::text(Role("words".to_owned()), "Welcome"),
        ]);
        let mut timers = vec![sermon, service, walk_in];
        let words = |timers: &[Timer]| -> Vec<String> {
            at_rest(&slide, timers).objects.iter().filter_map(|o| o.as_text().map(str::to_owned)).collect()
        };
        let expected = ["05:00", "01:05:09", "1:05:09", "65", "90", "[Timer]", "[Clock]", "Welcome"];
        assert_eq!(words(&timers), expected, "each box in its own format; no hours under an hour");
        assert!(words(&timers).iter().all(|word| !word.contains("Sermon")), "no timer's name");
        // Running, or stopped part way, the picture still shows the time it starts from.
        let now = Instant::now();
        timers[0].start(now - std::time::Duration::from_secs(70));
        timers[1].start(now - std::time::Duration::from_secs(9));
        timers[1].stop(now, 0);
        assert_eq!(words(&timers), expected);
        // What it shows changes with the timers' settings, and only with them.
        let said = timers_said(&timers);
        timers[0].reset(0);
        assert_eq!(timers_said(&timers), said, "starting and stopping are not a change");
        timers[0].kind = timers::Kind::Countdown { seconds: 10 * 60 };
        assert_ne!(timers_said(&timers), said);
        assert_eq!(words(&timers)[0], "10:00");
        timers.remove(0);
        assert_eq!(words(&timers)[0], "[Timer]", "a timer deleted: a plain placeholder");
        // A slide with no box linked to a timer is not copied.
        let plain = Slide::new(vec![Object::text(Role::primary(), "Hi")]);
        assert!(matches!(at_rest(&plain, &timers), Cow::Borrowed(_)));
        assert!(shows_a_timer(&slide) && !shows_a_timer(&plain));
    }

    #[test]
    fn on_the_screens_a_box_shows_its_timer_by_time_alone() {
        let mut sermon = Timer::new("Sermon".to_owned());
        sermon.kind = timers::Kind::Countdown { seconds: 30 * 60 };
        let slide = Slide::new(vec![
            timer_box(sermon.id, TimerFormat::Automatic),
            timer_box(sp_model::Uuid::new_v4(), TimerFormat::Automatic),
        ]);
        let timers = [sermon];
        let filled = fill(&slide, &Values { timers: &timers, ..Values::default() });
        assert_eq!(filled.objects[0].as_text(), Some("30:00"));
        // A timer deleted shows nothing on the screens, not a placeholder.
        assert_eq!(filled.objects[1].as_text(), Some(""));
        // A box showing the next slide, which has a box showing a timer: its time, not its name.
        let mut next = Slide::new(vec![Object::text(Role::primary(), "Welcome")]);
        next.objects.push(timer_box(timers[0].id, TimerFormat::Automatic));
        let mut showing_next = Object::text(Role::primary(), "[Next Slide]");
        showing_next.link = Some(TextLink::NEXT_SLIDE);
        let slide = Slide::new(vec![showing_next]);
        let filled = fill(&slide, &Values { timers: &timers, next: Some(&next), ..Values::default() });
        assert_eq!(filled.objects[0].as_text(), Some("Welcome\n30:00"));
        let filled = fill(&slide, &Values { timers: &[], next: Some(&next), ..Values::default() });
        assert_eq!(filled.objects[0].as_text(), Some("Welcome"), "a timer deleted: nothing");
        // So it is drawn again each second, as the timer's own box is; not for a next slide
        // without one, or with none.
        assert!(ticks(&slide, Some(&next)));
        assert!(!ticks(&slide, Some(&Slide::new(vec![Object::text(Role::primary(), "Two")]))));
        assert!(!ticks(&slide, None));
    }

    #[test]
    fn two_boxes_can_show_the_same_timer_in_different_formats() {
        let mut timer = Timer::new("Service".to_owned());
        timer.kind = timers::Kind::Countdown { seconds: 3909 };
        let timers = [timer];
        let boxes = [TimerFormat::MinutesSeconds, TimerFormat::SecondsOnly].map(|format| {
            let mut object = Object::text(Role::primary(), "[Timer]");
            object.link = Some(TextLink::Timer { id: Some(timers[0].id), format });
            object
        });
        let slide = Slide::new(boxes.to_vec());
        let filled = fill(&slide, &Values { timers: &timers, ..Values::default() });
        assert_eq!(filled.objects[0].as_text(), Some("65:09"));
        assert_eq!(filled.objects[1].as_text(), Some("3909"));
    }

    /// A box on a slide linked to `link`, with its placeholder.
    fn linked(link: TextLink) -> Object {
        let mut object = Object::text(Role::primary(), placeholder(link));
        object.link = Some(link);
        object
    }

    #[test]
    fn a_box_can_show_the_first_timer_running_as_a_stage_timer_does() {
        let (mut walk_in, mut sermon) = (Timer::new("Walk in".to_owned()), Timer::new("Sermon".to_owned()));
        walk_in.kind = timers::Kind::Countdown { seconds: 5 * 60 };
        sermon.kind = timers::Kind::Countdown { seconds: 30 * 60 };
        let slide = Slide::new(vec![linked(TextLink::FIRST_TIMER)]);
        let mut timers = vec![walk_in, sermon];
        let shown = |timers: &[Timer]| {
            fill(&slide, &Values { timers, ..Values::default() }).objects[0].as_text().map(str::to_owned)
        };
        // While none is running it shows nothing on the screens, and its placeholder at rest.
        assert_eq!(shown(&timers).as_deref(), Some(""));
        assert_eq!(at_rest(&slide, &timers).objects[0].as_text(), Some("[Timer]"));
        // Then the time of the first one that is.
        timers[1].start(Instant::now());
        let time = shown(&timers).unwrap();
        assert!(time == "30:00" || time == "29:59", "{time}");
        assert!(ticks(&slide, None) && shows_a_timer(&slide));
        timers[0].start(Instant::now());
        let time = shown(&timers).unwrap();
        assert!(time == "05:00" || time == "04:59", "the first in the list: {time}");
        // Saved, it reads back as the first one running.
        let read: Slide = serde_json::from_str(&serde_json::to_string(&slide).unwrap()).unwrap();
        assert_eq!(read.objects[0].link, Some(TextLink::FIRST_TIMER));
    }

    #[test]
    fn a_box_showing_the_notes_shows_the_lines_it_is_set_to() {
        let mut slide = Slide::new(vec![linked(TextLink::NOTES), linked(TextLink::Notes { lines: 2 })]);
        slide.notes = Some("First\nSecond\nThird".to_owned());
        let filled = fill(&slide, &Values::default());
        assert_eq!(filled.objects[0].as_text(), Some("First\nSecond\nThird"), "0: all of them");
        assert_eq!(filled.objects[1].as_text(), Some("First\nSecond"), "the first two, from the top");
    }

    #[test]
    fn a_box_showing_the_next_slide_shows_the_languages_it_is_set_to() {
        let next_song =
            Slide::new(vec![Object::text(Role::primary(), "One"), Object::text(Role::translation(), "Один")]);
        let mut next_passage = Slide::new(vec![
            Object::text(Role::primary(), "For God so loved"),
            Object::text(Role::translation(), "Ибо так возлюбил"),
        ]);
        next_passage.template = Some(BIBLE_TEMPLATE);
        let shows = |songs, bible, next: &Slide| {
            let slide = Slide::new(vec![linked(TextLink::NextSlide { songs, bible })]);
            fill(&slide, &Values { next: Some(next), ..Values::default() }).objects[0].as_text().unwrap().to_owned()
        };
        use StageWords::{All, Main, Translation};
        assert_eq!(shows(All, All, &next_song), "One\nОдин");
        assert_eq!(shows(Main, All, &next_song), "One");
        assert_eq!(shows(Translation, All, &next_song), "Один");
        // A passage's slide by the Bible setting, and a song's never by it.
        assert_eq!(shows(Translation, All, &next_passage), "For God so loved\nИбо так возлюбил");
        assert_eq!(shows(All, Main, &next_passage), "For God so loved");
        assert_eq!(shows(All, Main, &next_song), "One\nОдин");
        // Saved and read again, a box keeps its choice; every language is written as nothing.
        let mut object = linked(TextLink::NextSlide { songs: Main, bible: All });
        let saved = serde_json::to_string(&object).unwrap();
        assert!(saved.contains(r#""songs":"main""#) && !saved.contains("bible"), "{saved}");
        assert_eq!(serde_json::from_str::<Object>(&saved).unwrap(), object);
        object.link = Some(TextLink::NEXT_SLIDE);
        assert!(!serde_json::to_string(&object).unwrap().contains("songs"));
    }

    #[test]
    fn a_theme_layouts_linked_text_shows_each_slides_own_value() {
        // A layout with a box linked to the song's title, as the Theme Editor adds it.
        let mut theme = Theme::builtin();
        let mut layout = theme.templates[0].as_slide("Words");
        let mut title = linked(TextLink::SongTitle);
        title.role = None;
        layout.objects.push(title.clone());
        theme.templates[0] = theme.templates[0].with_slide(&layout);
        let theme = Theme::from_json(&theme.to_json()).unwrap();
        let kept = theme.templates[0].objects.iter().find(|object| object.id == title.id).expect("kept");
        assert!(kept.is_linked_text() && !ThemeTemplate::is_fixed_text(kept), "never fixed text");
        // Two slides of two songs: each shows its own song's title.
        let drawn = |words: &str, song: &str| {
            let mut slide = Slide::new(vec![Object::text(Role::primary(), words)]);
            slide.template = Some(theme.templates[0].id);
            assert!(layout_links(&slide, &theme));
            fill_layout(&mut slide, &theme, &Values { title: Some(song), ..Values::default() });
            let layer = sp_render::layout_objects(&slide, &theme).expect("the layout's objects");
            layer.objects.iter().find(|object| object.id == title.id).and_then(|o| o.as_text().map(str::to_owned))
        };
        assert_eq!(drawn("Amazing grace", "Amazing Grace").as_deref(), Some("Amazing Grace"));
        assert_eq!(drawn("Holy, holy, holy", "Holy, Holy, Holy").as_deref(), Some("Holy, Holy, Holy"));
        // A title does not change as time passes, so it is not drawn again each second.
        let mut slide = Slide::new(Vec::new());
        slide.template = Some(theme.templates[0].id);
        assert!(!layout_ticks(&slide, &theme, None, None));
    }

    /// A theme layout's own objects follow live values as a slide's do (`theme link`): a bar
    /// drawn to its share, text with fields, and an object shown only while a value holds
    /// something; the slide's own words are left as they are.
    #[test]
    fn a_theme_layouts_objects_follow_live_values() {
        let mut store = crate::live_values::LiveValues::default();
        for (name, settings) in [("fundraiser", &["kind=record", "prefix=$"][..]), ("banner", &[])] {
            let mut entry = crate::live_values::Entry::new(name.to_owned());
            let settings: Vec<String> = settings.iter().map(|s| (*s).to_owned()).collect();
            crate::live_values::options(&mut entry, &settings, false).unwrap();
            store.entries.push(entry);
        }
        store.set_document(r#"{"fundraiser": {"raised": 15200, "goal": 50000}}"#, 1).unwrap();
        let shown = store.refresh(Instant::now(), 1, crate::i18n::Language::English).shown.unwrap();
        let mut theme = Theme::builtin();
        let mut layout = theme.templates[0].as_slide("Words");
        let mut bar = Object::shape(sp_model::Shape::Rectangle);
        bar.value_links = Some(Box::new(ValueLinks {
            fill: sp_model::FillLink::parse("fundraiser.raised / fundraiser.goal"),
            ..ValueLinks::default()
        }));
        let mut total = Object::text(Role::primary(), "{fundraiser.raised:money} raised");
        total.role = None;
        total.link = Some(TextLink::Fields);
        let mut banner = Object::text(Role::primary(), "Breaking news");
        banner.role = None;
        banner.value_links =
            Some(Box::new(ValueLinks { show_when: Some("banner".to_owned()), ..ValueLinks::default() }));
        layout.objects.extend([bar.clone(), total.clone(), banner.clone()]);
        theme.templates[0] = theme.templates[0].with_slide(&layout);
        let theme = Theme::from_json(&theme.to_json()).unwrap();
        let mut slide = Slide::new(vec![Object::text(Role::primary(), "Amazing grace")]);
        slide.template = Some(theme.templates[0].id);
        assert!(layout_links(&slide, &theme), "the layout follows values");
        fill_layout(&mut slide, &theme, &Values { live_values: Some(&shown), ..Values::default() });
        let layer = sp_render::layout_objects(&slide, &theme).expect("the layout's objects");
        let drawn = |id: Uuid| layer.objects.iter().find(|object| object.id == id);
        let kept = theme.templates[0].objects.iter().find(|object| object.id == bar.id).expect("the bar is kept");
        let (whole, filled) = (kept.frame.unwrap(), drawn(bar.id).expect("the bar is drawn").frame.unwrap());
        assert!((filled.w - whole.w * 0.304).abs() < 0.01 && filled.x == whole.x, "{filled:?} of {whole:?}");
        assert_eq!(drawn(total.id).and_then(Object::as_text), Some("$15,200 raised"));
        assert!(drawn(banner.id).is_none(), "the banner value holds nothing, so it isn't drawn");
        assert_eq!(slide.objects[0].as_text(), Some("Amazing grace"), "the slide's own words are its own");
        // Nothing set: the bar isn't drawn either; the theme itself is left as it was.
        fill_layout(&mut slide, &theme, &Values { live_values: Some(&Default::default()), ..Values::default() });
        let layer = sp_render::layout_objects(&slide, &theme).expect("the layout's objects");
        assert!(!layer.objects.iter().any(|object| object.id == bar.id));
        assert_eq!(theme.templates[0].objects.iter().find(|object| object.id == bar.id).unwrap().frame, Some(whole));
    }
}
