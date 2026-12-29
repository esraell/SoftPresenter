//! What a stage screen shows, in a layout of its own: the words on screen now, the next
//! slide's words, the time, a timer, the slide's notes, the song's title and group, the stage
//! message, and a picture of what an audience screen shows. Layouts are kept in
//! `stage-layouts.json`; each stage screen picks one.
//!
//! A layout is a list of objects, as a slide is, edited with the slide editor: each item (the
//! words now, the clock…) is a text object whose role says what it shows, beside shapes,
//! pictures, words of its own and screen pictures, in order from the back. It is kept as a
//! theme's template (`ThemeTemplate`): its `objects` are the layout's objects, each item with
//! its whole look and no words of its own; its `boxes` hold, for each item, the look and place
//! of its first object, as layouts saved before items were objects held them. A layout saved
//! then has boxes and no item objects: each of its items becomes an object with its box's look
//! and place, in the order they were drawn then, so it looks as it did.

use std::borrow::Cow;

use sp_model::{
    Align, BoxStyle, ClockFormat, ClockHours, Object, ObjectKind, Rgba, Role, Slide, SlideRect, StageShows, StageWords,
    TextLink, TextStyle, Theme, ThemeTemplate, Uuid, VAlign,
};

use crate::i18n::{t, tf};

/// Where the Edit view's draft of a stage layout says it is from: no song, and the layout by
/// its place in the list as the slide (as a prop's draft has `PROP_SLOT`).
pub const STAGE_SLOT: usize = usize::MAX - 2;

pub(crate) const NOW: &str = "now";
pub(crate) const NEXT_LABEL: &str = "next-label";
pub(crate) const NEXT: &str = "next";
pub(crate) const CLOCK: &str = "clock";
pub(crate) const TIMER: &str = "timer";
pub(crate) const MESSAGE: &str = "stage-message";
pub(crate) const NOTES: &str = "notes";
pub(crate) const TITLE: &str = "song-title";
pub(crate) const GROUP: &str = "group";

/// What a stage layout can show: each item's role, its name, and words to stand in for it in
/// the editor, in English (the command line's words); the window says them with [`item_name`]
/// and [`item_sample`].
pub const ITEMS: [(&str, &str, &str); 9] = [
    (NOW, "Current Slide", "The words on screen now"),
    (NEXT, "Next Slide", "The next slide's words"),
    (NEXT_LABEL, "Next Label", "NEXT"),
    (CLOCK, "Clock", "10:42"),
    (TIMER, "Timer", "24:10"),
    (NOTES, "Slide Notes", "Notes for the slide on screen"),
    (TITLE, "Song Title", "Song Title"),
    (GROUP, "Group", "Chorus"),
    (MESSAGE, "Stage Message", "A note for the stage"),
];

/// An item's name, by its role, in the window's language.
pub fn item_name(role: &Role) -> &'static str {
    match role.0.as_str() {
        NOW => t("tools.stage.item.now", "Current Slide"),
        NEXT => t("tools.stage.item.next", "Next Slide"),
        NEXT_LABEL => t("tools.stage.item.next_label", "Next Label"),
        CLOCK => t("tools.stage.item.clock", "Clock"),
        TIMER => t("tools.stage.item.timer", "Timer"),
        NOTES => t("tools.stage.item.notes", "Slide Notes"),
        TITLE => t("tools.stage.item.title", "Song Title"),
        GROUP => t("tools.stage.item.group", "Group"),
        MESSAGE => t("tools.stage.item.message", "Stage Message"),
        _ => t("tools.stage.item.other", "Item"),
    }
}

/// An item's stand-in words for the editor, by its role, in the window's language.
pub fn item_sample(role: &Role) -> &'static str {
    match role.0.as_str() {
        NOW => t("tools.stage.sample.now", "The words on screen now"),
        NEXT => t("tools.stage.sample.next", "The next slide's words"),
        NEXT_LABEL => t("tools.stage.next_word", "NEXT"),
        NOTES => t("tools.stage.sample.notes", "Notes for the slide on screen"),
        TITLE => t("tools.stage.sample.title", "Song Title"),
        GROUP => t("tools.stage.sample.group", "Chorus"),
        MESSAGE => t("tools.stage.sample.message", "A note for the stage"),
        // The clock's and the timer's stand-ins are times, the same in every language: a timer
        // shows its time alone, never its name.
        _ => ITEMS.iter().find(|(have, _, _)| *have == role.0).map_or("", |(_, _, sample)| sample),
    }
}

/// A line saying what a stage item shows, under its Shows row in the inspector: none for the
/// clock and the notes, which say it with their rows.
pub fn item_about(item: &str, link: Option<TextLink>) -> Option<&'static str> {
    Some(match item {
        TIMER if matches!(link, Some(TextLink::Timer { id: Some(_), .. })) => {
            t("editor.item.timer.this", "Shows this timer's time, running or not.")
        }
        TIMER => t(
            "editor.item.timer.first.about",
            "Shows the time of the first timer that is running, and nothing while none is.",
        ),
        NOW => t("editor.item.now", "The words of the slide on screen."),
        NEXT => t("editor.item.next", "The words of the slide that Next would show."),
        NEXT_LABEL => t("editor.item.next_label", "NEXT, while there is a next slide."),
        TITLE => t("editor.item.song_title", "The title of the song on screen."),
        GROUP => t("editor.item.group", "The group of the slide on screen."),
        MESSAGE => t("editor.item.message", "The stage message, while it is showing; red unless its box has a fill."),
        _ => return None,
    })
}

/// The item that shows what a link shows, where a stage has one: added from Add › Linked Text, a
/// stage takes the item (which is left off the stage, fill and all, while it has nothing to
/// show), and a box linked to anything else (the date, the slide's label, the copyright line).
pub fn item_for(link: TextLink) -> Option<&'static str> {
    match link {
        TextLink::Clock { .. } => Some(CLOCK),
        TextLink::Timer { .. } => Some(TIMER),
        TextLink::Notes { .. } => Some(NOTES),
        TextLink::NextSlide { .. } => Some(NEXT),
        TextLink::SongTitle => Some(TITLE),
        TextLink::Group => Some(GROUP),
        TextLink::StageMessage => Some(MESSAGE),
        TextLink::Date | TextLink::SlideLabel | TextLink::Copyright | TextLink::Fields => None,
    }
}

/// A box for a stage item, in its place, at its size and colour.
pub fn item_box(role: &str, rect: SlideRect, size: f32, fill: Rgba, align: Align, valign: VAlign) -> BoxStyle {
    BoxStyle {
        role: Role(role.to_owned()),
        name: None,
        rect,
        size,
        min_size: (size * 0.4).max(18.0),
        fill,
        align,
        valign,
        outline_width: 0.0,
        shadow: false,
        ..base_box()
    }
}

/// The layouts SoftPresenter comes with.
pub fn builtin_layouts() -> Vec<ThemeTemplate> {
    let id = |n: u128| Uuid::from_u128(0x7374_6167_6500_0000_0000_0000_0000_0000 + n);
    let rect = |x: f32, y: f32, w: f32, h: f32| SlideRect { x, y, w, h };
    let (white, grey, yellow, green) =
        (Rgba::WHITE, Rgba::rgb(140, 140, 140), Rgba::rgb(255, 200, 60), Rgba::rgb(120, 220, 140));
    let clock = || item_box(CLOCK, rect(1360.0, 24.0, 520.0, 90.0), 64.0, white, Align::Right, VAlign::Middle);
    let timer = || item_box(TIMER, rect(60.0, 24.0, 900.0, 90.0), 64.0, green, Align::Left, VAlign::Middle);
    let message = || item_box(MESSAGE, rect(0.0, 120.0, 1920.0, 110.0), 64.0, white, Align::Center, VAlign::Middle);
    [
        ThemeTemplate {
            objects: Vec::new(),
            in_front: Vec::new(),
            songs: true,
            bible: false,
            free_form: false,
            id: id(2),
            name: t("tools.stage.layout.words_next", "Words and Next").to_owned(),
            boxes: vec![
                item_box(NOW, rect(60.0, 130.0, 1800.0, 560.0), 110.0, white, Align::Center, VAlign::Middle),
                BoxStyle {
                    weight: 600,
                    ..item_box(NEXT_LABEL, rect(60.0, 712.0, 600.0, 50.0), 34.0, grey, Align::Left, VAlign::Middle)
                },
                item_box(NEXT, rect(60.0, 770.0, 1800.0, 280.0), 64.0, yellow, Align::Center, VAlign::Top),
                clock(),
                timer(),
                message(),
            ],
        },
        ThemeTemplate {
            objects: Vec::new(),
            in_front: Vec::new(),
            songs: true,
            bible: false,
            free_form: false,
            id: id(3),
            name: t("tools.stage.layout.words_only", "Words Only").to_owned(),
            boxes: vec![
                item_box(NOW, rect(60.0, 130.0, 1800.0, 900.0), 140.0, white, Align::Center, VAlign::Middle),
                clock(),
                message(),
            ],
        },
        ThemeTemplate {
            objects: Vec::new(),
            in_front: Vec::new(),
            songs: true,
            bible: false,
            free_form: false,
            id: id(4),
            name: t("tools.stage.layout.words_notes", "Words and Notes").to_owned(),
            boxes: vec![
                item_box(GROUP, rect(60.0, 24.0, 900.0, 90.0), 56.0, grey, Align::Left, VAlign::Middle),
                item_box(NOW, rect(60.0, 130.0, 1800.0, 520.0), 100.0, white, Align::Center, VAlign::Middle),
                item_box(NOTES, rect(60.0, 680.0, 1800.0, 370.0), 56.0, yellow, Align::Left, VAlign::Top),
                clock(),
                message(),
            ],
        },
        ThemeTemplate {
            objects: Vec::new(),
            in_front: Vec::new(),
            songs: true,
            bible: false,
            free_form: false,
            id: id(5),
            name: t("tools.stage.layout.clock_timer", "Clock and Timer").to_owned(),
            boxes: vec![
                item_box(TITLE, rect(60.0, 24.0, 1800.0, 90.0), 56.0, grey, Align::Center, VAlign::Middle),
                item_box(CLOCK, rect(60.0, 220.0, 1800.0, 380.0), 300.0, white, Align::Center, VAlign::Middle),
                item_box(TIMER, rect(60.0, 640.0, 1800.0, 300.0), 160.0, green, Align::Center, VAlign::Middle),
                message(),
            ],
        },
    ]
    .iter()
    .map(normalized)
    .collect()
}

/// The look a stage box of a kind starts with: Add gives it, and Back to stage look gives it
/// again. An item (the clock, a timer, the words now…) has its own: its box's look in the first
/// built-in layout that shows it (font, weight, size, colour, alignment), whole, as that layout's
/// object keeps it, and never where its box is or how big. A box linked to what no item shows
/// (the date, the slide's label, the copyright line) has the plain stage look at 72 points, and
/// words of the layout's own the plain stage look, as Add › Text gives them. Its minimum size is
/// the layout's box's for that item, as it always was.
pub fn starting_look(item: Option<&str>, linked: bool) -> TextStyle {
    let built_in = item.and_then(|item| {
        builtin_layouts()
            .into_iter()
            .flat_map(|layout| layout.objects)
            .find(|object| item_of(object) == Some(item))
            .and_then(|object| object.text_style().cloned())
    });
    match built_in {
        Some(look) => look,
        None if linked => TextStyle { size: Some(72.0), ..TextStyle::default() },
        None => TextStyle::default(),
    }
}

/// The order the items were drawn in before they were objects, back first: a layout saved
/// then has its items made into objects in this order, so they overlap as they did.
const DRAWN_BEFORE: [&str; 9] = [CLOCK, TIMER, NOW, NOTES, TITLE, GROUP, NEXT_LABEL, NEXT, MESSAGE];

/// True when a role is one of the items a stage layout can show.
pub fn is_item(role: &Role) -> bool {
    ITEMS.iter().any(|(have, _, _)| *have == role.0)
}

/// The item a text object shows, if it shows one.
pub fn item_of(object: &Object) -> Option<&'static str> {
    let role = object.role.as_ref().filter(|_| matches!(object.kind, ObjectKind::Text { .. }))?;
    ITEMS.iter().find(|(have, _, _)| *have == role.0).map(|(have, _, _)| *have)
}

/// An id for an item's object that is the same at every start until the layout is saved, so
/// a layout from before items were objects is the same each time it is read.
fn item_id(layout: Uuid, role: &str) -> Uuid {
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for byte in role.bytes() {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    Uuid::from_u128(layout.as_u128() ^ hash)
}

/// The object an item's box stands for, as a layout from before items were objects has it:
/// the box's place and whole look, and no words.
fn item_object(layout: Uuid, style: &BoxStyle) -> Object {
    let mut object = Object::text(style.role.clone(), "");
    object.id = item_id(layout, &style.role.0);
    object.name = item_name(&style.role).to_owned();
    object.frame = Some(style.rect);
    if let ObjectKind::Text { style: own, .. } = &mut object.kind {
        *own = TextStyle::all(style);
    }
    object
}

/// The link an item shows what it shows by, as every linked text box does, with the settings a
/// layout kept for it in `shows` before items had one: the clock (whose older layouts always
/// chose 12 or 24 hours, the built-in ones too), a timer, the notes, the next words, the song's
/// title and group, and the stage message. The words now and the NEXT label show what no link
/// does, and have none.
pub(crate) fn item_link(item: &str, shows: &StageShows) -> Option<TextLink> {
    Some(match item {
        CLOCK => {
            let hours =
                if shows.hours_24.unwrap_or(false) { ClockHours::TwentyFourHour } else { ClockHours::TwelveHour };
            TextLink::Clock { format: Some(ClockFormat { hours, seconds: shows.seconds.unwrap_or(false) }) }
        }
        TIMER => TextLink::Timer { id: shows.timer, format: shows.timer_format },
        NOTES => TextLink::Notes { lines: shows.lines },
        NEXT => TextLink::NextSlide { songs: shows.songs, bible: shows.bible },
        TITLE => TextLink::SongTitle,
        GROUP => TextLink::Group,
        MESSAGE => TextLink::StageMessage,
        _ => return None,
    })
}

/// Whether an item has a link of the kind it shows (a clock with its form, which the first
/// linked clocks lacked).
fn has_its_link(object: &Object, twin: TextLink) -> bool {
    match object.link {
        Some(TextLink::Clock { format }) => format.is_some() && twin.same_kind(TextLink::CLOCK),
        Some(link) => link.same_kind(twin),
        None => false,
    }
}

/// Whether an object still keeps settings in `shows` that its link holds now (see [`link_item`]).
fn needs_link(object: &Object) -> bool {
    let twin = item_of(object).and_then(|item| item_link(item, &object.shows));
    twin.is_some_and(|twin| !has_its_link(object, twin) || !object.shows.is_default())
        || (object.is_clock() && (object.shows.hours_24.is_some() || object.shows.seconds.is_some()))
}

/// Moves an item's settings from `shows` into its link, so they are in one place, as every
/// linked box keeps them, and set with the same rows in every editor. A link it has already is
/// kept (a layout read from a file has its settings from `shows` first: [`follow_shows`]). The
/// words now keep their choice of words in `shows`, having no link.
pub(crate) fn link_item(object: &mut Object) {
    if let Some(twin) = item_of(object).and_then(|item| item_link(item, &object.shows)) {
        if !has_its_link(object, twin) {
            object.link = Some(twin);
        }
        object.shows = StageShows::default();
    }
    if object.is_clock() {
        object.shows.hours_24 = None;
        object.shows.seconds = None;
    }
}

/// A layout's objects, back first: those it keeps, then an object for each item it has a box
/// for and no object (a layout saved before items were objects), in the order they were drawn.
pub fn objects(layout: &ThemeTemplate) -> Cow<'_, [Object]> {
    let has_object = |role: &str| layout.objects.iter().any(|object| item_of(object) == Some(role));
    let missing: Vec<&BoxStyle> = DRAWN_BEFORE
        .iter()
        .filter(|role| !has_object(role))
        .filter_map(|role| layout.boxes.iter().find(|style| style.role.0 == *role))
        .collect();
    if missing.is_empty() && !layout.objects.iter().any(needs_link) {
        return Cow::Borrowed(&layout.objects);
    }
    let mut all = layout.objects.clone();
    all.extend(missing.into_iter().map(|style| item_object(layout.id, style)));
    all.iter_mut().for_each(link_item);
    Cow::Owned(all)
}

/// The layout with an object for each of its items (see [`objects`]).
pub fn normalized(layout: &ThemeTemplate) -> ThemeTemplate {
    match objects(layout) {
        Cow::Borrowed(_) => layout.clone(),
        Cow::Owned(objects) => ThemeTemplate { objects, ..layout.clone() },
    }
}

/// The look an item's words have in the editor before anything is changed: the plain stage
/// look, at the item's place. The editor keeps each object's own look as its difference from
/// this, which does not change while it is open, so undo gives back the look it took away.
fn editor_box(role: Role, rect: SlideRect, min_size: f32) -> BoxStyle {
    BoxStyle { role, rect, min_size, ..base_box() }
}

/// The theme the editor works with on a layout: the plain stage look for every item and for
/// words of its own, and nothing drawn behind (the layout's objects are all on the slide).
pub fn editor_theme(layout: &ThemeTemplate) -> Theme {
    let mut boxes = vec![base_box()];
    boxes.extend(layout.boxes.iter().map(|style| editor_box(style.role.clone(), style.rect, style.min_size)));
    Theme {
        id: Uuid::from_u128(0x7374_6167_6500_0000_0000_0000_0000_0002),
        name: "Stage".to_owned(),
        templates: vec![ThemeTemplate { boxes, objects: Vec::new(), ..layout.clone() }],
        background: None,
        background_picture: None,
        background_picture_name: None,
        versions: Vec::new(),
        end_look: sp_model::EndLook::default(),
    }
}

/// A layout as a slide for the editor: its objects, each item showing words that say what it
/// is.
pub fn as_slide(layout: &ThemeTemplate) -> Slide {
    let objects = objects(layout)
        .iter()
        .map(|object| {
            let mut object = object.clone();
            if let Some(item) = item_of(&object) {
                object.set_text(&sample_for(item, object.link));
            }
            object
        })
        .collect();
    Slide { template: Some(layout.id), ..Slide::new(objects) }
}

/// The layout as the editor left that slide: its objects as they are on it, each text object
/// with its whole look (an item with no words of its own), and each item's box following its
/// first object, for anything that reads the boxes.
pub fn with_slide(layout: &ThemeTemplate, slide: &Slide) -> ThemeTemplate {
    let mut boxes: Vec<BoxStyle> = Vec::new();
    let mut objects = Vec::with_capacity(slide.objects.len());
    for object in &slide.objects {
        let mut kept = object.clone();
        link_item(&mut kept);
        (kept.shown_paragraphs, kept.moving_paragraphs) = (None, Vec::new());
        let item = item_of(object);
        if let ObjectKind::Text { text, style, spans, paragraphs } = &mut kept.kind {
            let role = object.role.clone().unwrap_or_else(Role::primary);
            let rect = object.frame.unwrap_or(SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 });
            let min_size = layout.style_for(&role).map_or(30.0, |style| style.min_size);
            let look = style.over(&editor_box(role.clone(), rect, min_size));
            *style = TextStyle::all(&look);
            if let Some(item) = item {
                sp_model::edit_text(text, spans, paragraphs, 0, usize::MAX, "");
                if !boxes.iter().any(|have| have.role.0 == item) {
                    let mut mirror = layout
                        .style_for(&role)
                        .cloned()
                        .unwrap_or_else(|| item_box(item, rect, look.size, look.fill, look.align, look.valign));
                    mirror = style.over(&mirror);
                    mirror.rect = rect;
                    boxes.push(mirror);
                }
            }
        }
        objects.push(kept);
    }
    // The boxes keep the order they had, new ones after; a box for something that is not an
    // item (none are made) is kept as it was.
    let place = |style: &BoxStyle| layout.boxes.iter().position(|have| have.role == style.role).unwrap_or(usize::MAX);
    boxes.sort_by_key(place);
    boxes.extend(layout.boxes.iter().filter(|style| !is_item(&style.role)).cloned());
    ThemeTemplate { boxes, objects, ..layout.clone() }
}

/// A layout as a theme, to draw a stage screen with: the layout with its objects (the stage's
/// slide carries each of them itself, so none is drawn behind it twice), each item's box, and
/// the plain stage look for words of its own.
pub fn theme_for(layout: &ThemeTemplate) -> Theme {
    let mut layout = normalized(layout);
    if layout.style_for(&Role::primary()).is_none() {
        layout.boxes.push(base_box());
    }
    Theme {
        id: Uuid::from_u128(0x7374_6167_6500_0000_0000_0000_0000_0001),
        name: "Stage".to_owned(),
        templates: vec![layout],
        background: None,
        background_picture: None,
        background_picture_name: None,
        versions: Vec::new(),
        end_look: sp_model::EndLook::default(),
    }
}

/// The layout a stage screen asks for, or the first one if it asks for none (or one deleted).
pub fn layout_for(layouts: &[ThemeTemplate], wanted: Option<Uuid>) -> Cow<'_, ThemeTemplate> {
    wanted
        .and_then(|id| layouts.iter().find(|layout| layout.id == id))
        .or(layouts.first())
        .map_or_else(|| Cow::Owned(builtin_layouts().remove(0)), Cow::Borrowed)
}

/// A new layout, laid out like the first built-in one, with ids of its own.
pub fn new_layout(name: String) -> ThemeTemplate {
    copy_of(&builtin_layouts().remove(0), name)
}

/// A copy of a layout under another name, with ids of its own.
pub fn copy_of(layout: &ThemeTemplate, name: String) -> ThemeTemplate {
    let objects = objects(layout).iter().map(|object| Object { id: Uuid::new_v4(), ..object.clone() }).collect();
    ThemeTemplate { id: Uuid::new_v4(), name, objects, bible: false, ..layout.clone() }
}

/// Which audience screen a screen picture shows: the one it names while that is still an
/// audience screen, otherwise the first audience screen. The second part is true when it
/// names a screen it cannot show (gone, or now a stage screen) and shows the first instead.
/// `None` when there is no audience screen at all.
pub fn source_screen(wanted: Option<Uuid>, screens: &[crate::screens::Screen]) -> (Option<Uuid>, bool) {
    let audience = |screen: &&crate::screens::Screen| screen.kind == crate::screens::Kind::Audience;
    match wanted {
        Some(id) if screens.iter().filter(audience).any(|screen| screen.id == id) => (Some(id), false),
        wanted => (screens.iter().find(audience).map(|screen| screen.id), wanted.is_some()),
    }
}

/// The layout with each screen picture naming the audience screen it shows now (see
/// [`source_screen`]), for the screens' thread, which knows no screen's order or kind. With no
/// audience screen it names none of them (`Uuid::nil()`), which is drawn as the audience
/// picture with no look of its own.
pub fn with_sources(layout: &ThemeTemplate, screens: &[crate::screens::Screen]) -> ThemeTemplate {
    let mut layout = normalized(layout);
    for object in &mut layout.objects {
        if let ObjectKind::Screen { screen, .. } = &mut object.kind {
            *screen = Some(source_screen(*screen, screens).0.unwrap_or(Uuid::nil()));
        }
    }
    layout
}

/// The layout with one of its objects (by its place among [`objects`]) moved to `frame`, its
/// box following it when it is an item's first.
pub fn with_frame(layout: &ThemeTemplate, index: usize, frame: SlideRect) -> ThemeTemplate {
    let mut slide = as_slide(layout);
    if let Some(object) = slide.objects.get_mut(index) {
        object.frame = Some(frame);
    }
    with_slide(layout, &slide)
}

/// What one of a layout's objects shows, in words, for the command line.
pub fn describe(object: &Object, screens: &[crate::screens::Screen]) -> String {
    let name_of = |id: Option<Uuid>| screens.iter().find(|screen| Some(screen.id) == id).map(|s| s.name.clone());
    match (&object.kind, item_of(object)) {
        (_, Some(item)) => {
            // In English, as the command line speaks: `ITEMS` keeps each item's English name.
            let name = ITEMS.iter().find(|(have, _, _)| *have == item).map_or("item", |(_, name, _)| name);
            format!("shows {}", name.to_lowercase())
        }
        (ObjectKind::Screen { screen, .. }, None) => {
            let (shows, fell_back) = source_screen(*screen, screens);
            match (screen, shows.and_then(|id| name_of(Some(id)))) {
                (_, None) => "a screen picture, with no audience screen to show".to_owned(),
                (None, Some(main)) => format!("what the main audience screen ({main}) shows"),
                (Some(_), Some(shown)) if fell_back => {
                    format!("what the main audience screen ({shown}) shows, as the screen it named has gone")
                }
                (Some(_), Some(shown)) => format!("what {shown} shows"),
            }
        }
        (ObjectKind::Text { text, .. }, None) => format!("the words \u{201c}{}\u{201d}", text.replace('\n', " / ")),
        (ObjectKind::Shape { shape, .. }, None) => format!("a shape ({})", shape.name().to_lowercase()),
        (ObjectKind::Image { file, .. }, None) => format!("a picture ({file})"),
        (ObjectKind::Web { url }, None) if crate::voxlive_web_address(url) => {
            format!("VoxLive's live display ({}, address not shown)", crate::web_host(url))
        }
        (ObjectKind::Web { url }, None) => format!("a web page ({url})"),
        (ObjectKind::Ndi { source, .. }, None) if source.is_empty() => "an NDI source (none chosen)".to_owned(),
        (ObjectKind::Ndi { source, .. }, None) => format!("an NDI source ({})", sp_model::ndi_short_name(source)),
        (ObjectKind::Mirror { .. }, None) => "an AirPlay screen".to_owned(),
    }
}

/// The objects of the layouts the stage screens show while they are on, each layout once: the
/// app opens their web pages and plays their videos, as it does a slide's on screen.
pub fn shown_objects(state: &crate::home::HomeState) -> Vec<Object> {
    if !state.stage_on {
        return Vec::new();
    }
    let mut seen = Vec::new();
    let mut shown = Vec::new();
    let stages = state.screens.iter().filter(|screen| screen.kind == crate::screens::Kind::Stage && !screen.is_off());
    for screen in stages {
        let layout = layout_for(&state.stage_layouts, screen.stage_layout);
        if !seen.contains(&layout.id) {
            seen.push(layout.id);
            shown.extend(objects(&layout).iter().filter(|object| !object.hidden).cloned());
        }
    }
    shown
}

/// The audience screens the stage screens going out show pictures of, each once (by id, as
/// [`with_sources`] picks them): their pictures are drawn from those screens' own, so what one
/// of them would show is on the stage too. None while the stage screens are off.
pub fn pictured(state: &crate::home::HomeState) -> Vec<Uuid> {
    if !state.stage_on {
        return Vec::new();
    }
    let mut found: Vec<Uuid> = Vec::new();
    let stages = state.screens.iter().filter(|screen| screen.kind == crate::screens::Kind::Stage && !screen.is_off());
    for screen in stages {
        let layout = with_sources(&layout_for(&state.stage_layouts, screen.stage_layout), &state.screens);
        for id in sources(&layout) {
            if !id.is_nil() && !found.contains(&id) {
                found.push(id);
            }
        }
    }
    found
}

/// The screens a layout's screen pictures show, each once, as [`with_sources`] left them.
pub fn sources(layout: &ThemeTemplate) -> Vec<Uuid> {
    let mut found = Vec::new();
    for object in layout.objects.iter().filter(|object| !object.hidden) {
        if let ObjectKind::Screen { screen: Some(id), .. } = &object.kind
            && !found.contains(id)
        {
            found.push(*id);
        }
    }
    found
}

fn file() -> Option<std::path::PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("stage-layouts.json"))
}

/// The stage layouts: the ones saved, or the built-in ones if none are; and a file there that
/// couldn't be read, kept aside (`whole_file`).
pub fn load_layouts() -> (Vec<ThemeTemplate>, Option<crate::whole_file::Unread>) {
    let (layouts, unread) = file().map_or((Vec::new(), None), |path| load_layouts_from(&path));
    (if layouts.is_empty() { builtin_layouts() } else { layouts }, unread)
}

fn load_layouts_from(path: &std::path::Path) -> (Vec<ThemeTemplate>, Option<crate::whole_file::Unread>) {
    crate::whole_file::read_or_default(path, crate::whole_file::What::StageLayouts, read_layouts)
}

/// Layouts from a file's words, each with an object for every item (none when it lists none).
/// The error, for the log, says why they can't be read.
fn read_layouts(text: &str) -> Result<Vec<ThemeTemplate>, String> {
    let mut layouts = serde_json::from_str::<Vec<ThemeTemplate>>(text).map_err(|e| e.to_string())?;
    layouts.iter_mut().flat_map(|layout| &mut layout.objects).for_each(follow_shows);
    Ok(layouts.iter().map(normalized).collect())
}

/// In a file, what a timer item, the notes and the next words show is in `shows`: this version
/// writes it there from the item's link ([`layouts_to_save_at`]), and dev.33, which never
/// changes an item's link and writes it back without these settings, changes `shows` alone. So
/// read, such an item takes its link from `shows` ([`link_item`]), but for a timer's format,
/// which dev.33 does not keep there: the link's, where `shows` has none. (A clock's link keeps
/// its form, which `shows` can't say when it is Automatic, and dev.33 writes without one.)
fn follow_shows(object: &mut Object) {
    if let (Some(TIMER | NOTES | NEXT), Some(link)) = (item_of(object), object.link) {
        if let (TextLink::Timer { format, .. }, sp_model::TimerFormat::Automatic) = (link, object.shows.timer_format) {
            object.shows.timer_format = format;
        }
        object.link = None;
    }
}

/// The stage layouts' file and what goes in it, for the library's writer to write (`writer`),
/// paced (`writer::Paced`). The error is a plain sentence.
pub fn layouts_to_save(layouts: &[ThemeTemplate], system_twelve: bool) -> Result<crate::writer::Save, String> {
    let path = file()
        .ok_or_else(|| t("media.no_place", "Could not find where to keep settings on this computer.").to_owned())?;
    Ok(layouts_to_save_at(path, layouts, system_twelve))
}

fn layouts_to_save_at(path: std::path::PathBuf, layouts: &[ThemeTemplate], system_twelve: bool) -> crate::writer::Save {
    let mut layouts: Vec<_> = layouts.iter().map(normalized).collect();
    // dev.33 reads an item's settings from `shows` (and the test builds a timer item's format):
    // each is written there from its link too.
    for object in layouts.iter_mut().flat_map(|layout| &mut layout.objects) {
        let (link, item, clock) = (object.link, item_of(object), object.is_clock());
        let shows = &mut object.shows;
        match (link, item) {
            (Some(TextLink::Clock { format }), _) if clock => {
                let format = format.unwrap_or(ClockFormat::LEGACY);
                shows.hours_24 = Some(!crate::clock::uses_twelve_hours(format.hours, system_twelve));
                shows.seconds = Some(format.seconds);
            }
            (Some(TextLink::Timer { id, format }), Some(TIMER)) => (shows.timer, shows.timer_format) = (id, format),
            (Some(TextLink::Notes { lines }), Some(NOTES)) => shows.lines = lines,
            (Some(TextLink::NextSlide { songs, bible }), Some(NEXT)) => (shows.songs, shows.bible) = (songs, bible),
            _ => {}
        }
    }
    let text = serde_json::to_string_pretty(&layouts).unwrap_or_default();
    crate::whole_file::settings_save(path, crate::whole_file::What::StageLayouts, text.into_bytes())
}

/// What the stage screens are told about the song on screen besides its slides.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct About {
    pub title: Option<String>,
    pub group: Option<String>,
}

/// The look every stage box starts from: bold, white, no outline or shadow.
fn base_box() -> BoxStyle {
    BoxStyle {
        role: Role::primary(),
        name: None,
        rect: SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 },
        font_family: sp_model::DEFAULT_FONT_FAMILY.to_owned(),
        weight: 700,
        italic: false,
        size: 96.0,
        min_size: 30.0,
        fill: Rgba::WHITE,
        background: None,
        background_gradient: None,
        align: Align::Center,
        outline_width: 0.0,
        outline_color: Rgba::BLACK,
        shadow: false,
        shadow_look: sp_model::Shadow::default(),
        valign: VAlign::Middle,
        caps: sp_model::Caps::None,
        underline: false,
        strike: false,
        scaling: sp_model::Scaling::TextDown,
        line_transform: sp_model::LineTransform::None,
        line_height: sp_model::LINE_HEIGHT,
        letter_spacing: 0.0,
        margins: [0.0; 4],
        line_fill: sp_model::LineFill::default(),
        list: Default::default(),
        scroll: Default::default(),
        paragraph_spacing: 0.0,
        baseline: 0.0,
        gradient: sp_model::Gradient::default(),
        columns: None,
    }
}

/// The words of a slide an item that shows them (the words now, the next words) shows, as it is
/// set to for the slide's kind (a Bible passage's or a song's): a block for each language, main
/// first, each with its boxes' words on their own lines in the slide's order. Words in one
/// language (nearly every slide) are one block, as the item always showed them; there is none
/// when the slide has no words it shows.
fn word_blocks(slide: &Slide, songs: StageWords, bible: StageWords) -> Vec<String> {
    use crate::links::{Language, language_of, shows_language};
    let chosen = crate::links::words_chosen(slide, songs, bible);
    let mut blocks: Vec<(Language, Vec<String>)> = Vec::new();
    for (role, text) in slide.texts() {
        let language = language_of(role.as_ref());
        if text.trim().is_empty() || !shows_language(chosen, language) {
            continue;
        }
        match blocks.iter_mut().find(|(have, _)| *have == language) {
            Some((_, texts)) => texts.push(text),
            None => blocks.push((language, vec![text])),
        }
    }
    blocks.sort_by_key(|(language, _)| *language);
    blocks.into_iter().map(|(_, texts)| texts.join("\n")).collect()
}

/// An item showing several blocks of words (two languages): a copy of its object for each, one
/// under another in its place, each laid out as words of their own with the item's whole look
/// (its box's fill and outline too), and a gap of half the words' size between two. Each block
/// is as tall as its share of the lines, so the languages come out the same size where they
/// fit; each is made smaller on its own where it doesn't. An item set in the middle keeps its
/// blocks together about the gaps. Turned or flipped, the blocks turn about the item's middle
/// together. The first keeps the item's id, so the layout's own copy of it is not drawn behind;
/// the others have ids made from it, the same each time.
fn apart(item: &Object, blocks: &[String], layout: &ThemeTemplate) -> Vec<Object> {
    let frame = item.frame.unwrap_or_else(|| layout.place_for(item.role.as_ref()));
    let look = item.text_style().and_then(|own| layout.text_style(item.role.as_ref(), own));
    let (size, valign) = look.map_or((base_box().size, VAlign::Middle), |look| (look.size, look.valign));
    let gap = (size * 0.5).min(frame.h * 0.1);
    let lines: Vec<f32> = blocks.iter().map(|block| block.lines().count().max(1) as f32).collect();
    let total: f32 = lines.iter().sum();
    let room = (frame.h - gap * (blocks.len() - 1) as f32).max(0.0);
    let last = blocks.len() - 1;
    let mut top = frame.y;
    let mut parts = Vec::with_capacity(blocks.len());
    for (at, (block, lines)) in blocks.iter().zip(lines).enumerate() {
        let band = SlideRect { y: top, h: room * lines / total, ..frame };
        top += band.h + gap;
        let mut part = item.clone();
        if at > 0 {
            part.id = item_id(item.id, &format!("block {at}"));
        }
        part.frame = Some(turned_with(item, frame, band));
        part.set_text(block);
        if valign == VAlign::Middle
            && let ObjectKind::Text { style, .. } = &mut part.kind
        {
            style.valign = Some(match at {
                0 => VAlign::Bottom,
                _ if at == last => VAlign::Top,
                _ => VAlign::Middle,
            });
        }
        parts.push(part);
    }
    parts
}

/// Where a band of an object's place goes as the object is turned or flipped: each block is
/// turned and flipped about its own middle when drawn, so its middle goes where turning and
/// flipping the whole object about its middle takes it.
fn turned_with(item: &Object, frame: SlideRect, band: SlideRect) -> SlideRect {
    if item.rotation == 0.0 && !item.flip_h && !item.flip_v {
        return band;
    }
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    let (mut dx, mut dy) = (band.x + band.w / 2.0 - cx, band.y + band.h / 2.0 - cy);
    if item.flip_h {
        dx = -dx;
    }
    if item.flip_v {
        dy = -dy;
    }
    let (sin, cos) = item.rotation.to_radians().sin_cos();
    let (x, y) = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
    SlideRect { x: x - band.w / 2.0, y: y - band.h / 2.0, ..band }
}

/// The words an item stands in with in the editor, as its link is set.
fn sample_for(item: &str, link: Option<TextLink>) -> String {
    match (item, link) {
        (CLOCK, Some(TextLink::Clock { format })) => crate::clock::Reading::sample(true).text(format),
        (CLOCK, _) => "10:42".to_owned(),
        // The timer's stand-in, in the parts of its time the item shows.
        (TIMER, Some(TextLink::Timer { format, .. })) => crate::timers::format_timer(24 * 60 + 10, format),
        (NOTES, Some(TextLink::Notes { lines })) if lines > 0 => (1..=lines)
            .map(|line| tf("tools.stage.sample.notes_line", "Line {line} of the notes", &[("line", &line.to_string())]))
            .collect::<Vec<_>>()
            .join("\n"),
        (other, _) => item_sample(&Role(other.to_owned())).to_owned(),
    }
}

/// Whether an object of a stage's picture shows a timer: a timer item, or words linked to one.
pub fn shows_a_timer(object: &Object) -> bool {
    item_of(object) == Some(TIMER) || matches!(object.link, Some(sp_model::TextLink::Timer { .. }))
}

/// A stage's picture that is not kept up to date (the Stage tab's): as [`slide`] draws it, with
/// every timer showing the time it starts from ([`at_rest`]), in the words on screen now and the
/// next too, so it changes when something else does, not as a timer runs.
pub fn still(
    now: Option<&Slide>,
    next: Option<&Slide>,
    overlay: &crate::output::Overlay,
    about: &About,
    layout: &ThemeTemplate,
) -> Slide {
    let now = now.map(|now| words_at_rest(now, &overlay.timers, true));
    let next = next.map(|next| words_at_rest(next, &overlay.timers, true));
    at_rest(&slide(now.as_deref(), next.as_deref(), overlay, about, layout), &overlay.timers)
}

/// What [`still`] shows but any timer's time (and whether each item shows), to tell when its
/// picture must be drawn again: not as a timer runs, which a countdown to a time of day would
/// otherwise do every second through the time it starts from.
pub fn still_said(
    now: Option<&Slide>,
    next: Option<&Slide>,
    overlay: &crate::output::Overlay,
    about: &About,
    layout: &ThemeTemplate,
) -> String {
    let now = now.map(|now| words_at_rest(now, &overlay.timers, false));
    let next = next.map(|next| words_at_rest(next, &overlay.timers, false));
    let shown = slide(now.as_deref(), next.as_deref(), overlay, about, layout);
    let parts: Vec<(bool, Option<&str>)> = shown
        .objects
        .iter()
        .map(|object| (object.hidden, if shows_a_timer(object) { None } else { object.as_text() }))
        .collect();
    format!("{parts:?}")
}

/// The words on screen now or next as [`still`] shows them: a box showing a timer says the time
/// it starts from (with `times`; nothing without), or nothing for a timer deleted (as on the
/// stage), and is no longer linked, so [`slide`] leaves those words as they are.
fn words_at_rest<'s>(slide: &'s Slide, timers: &[crate::timers::Timer], times: bool) -> Cow<'s, Slide> {
    if !crate::links::shows_a_timer(slide) {
        return Cow::Borrowed(slide);
    }
    let mut rest = slide.clone();
    for object in &mut rest.objects {
        if let Some(sp_model::TextLink::Timer { id, format }) = object.link {
            let words = if times && crate::links::timer_for(timers, id).is_some() {
                crate::links::timer_at_rest(id, format, timers)
            } else {
                String::new()
            };
            object.set_text(&words);
            object.link = None;
        }
    }
    Cow::Owned(rest)
}

/// A stage's picture ([`slide`]) as a picture that is not kept up to date draws it: each timer
/// item shows the time its timer starts from, in the item's format, and words linked to a timer
/// show it as a slide's picture does ([`crate::links::at_rest`]). Never a timer's name; an item
/// with nothing to show stays hidden.
pub fn at_rest(stage: &Slide, timers: &[crate::timers::Timer]) -> Slide {
    let mut still = crate::links::at_rest(stage, timers).into_owned();
    for object in &mut still.objects {
        if object.hidden || item_of(object) != Some(TIMER) {
            continue;
        }
        let Some(TextLink::Timer { id, format }) = object.link else { continue };
        if let Some(timer) = crate::links::timer_for(timers, id) {
            let start = timer.start_value(crate::timers::seconds_into_day());
            object.set_text(&crate::timers::format_timer(start, format));
        }
    }
    still
}

/// What an item shows now, as blocks of words drawn apart: one for every item but the words now
/// and the next words, which have one for each language they show ([`word_blocks`]; none for a
/// slide without words). `None` when it has nothing to show (no timer running, no next slide…):
/// then it is left off the stage, fill and all. What it shows and how is set in its link, as a
/// linked box's is (the words now, which no link shows, keep their choice of words in `shows`).
fn item_blocks(
    item: &str,
    object: &Object,
    now: Option<&Slide>,
    next: Option<&Slide>,
    overlay: &crate::output::Overlay,
    about: &About,
) -> Option<Vec<String>> {
    match (item, object.link) {
        (NOW, _) => now.map(|slide| word_blocks(slide, object.shows.songs, object.shows.bible)),
        (NEXT, Some(TextLink::NextSlide { songs, bible })) => next.map(|slide| word_blocks(slide, songs, bible)),
        (NEXT, _) => next.map(|slide| word_blocks(slide, StageWords::All, StageWords::All)),
        _ => item_value(item, object.link, now, next, overlay, about).map(|value| vec![value]),
    }
}

/// What an item other than the words now and the next words shows now, or `None` when it has
/// nothing to show.
fn item_value(
    item: &str,
    link: Option<TextLink>,
    now: Option<&Slide>,
    next: Option<&Slide>,
    overlay: &crate::output::Overlay,
    about: &About,
) -> Option<String> {
    match item {
        TIMER => {
            // Its time alone, in the parts the item shows: the timer is chosen in the editor,
            // and its name is not drawn.
            let (id, format) = match link {
                Some(TextLink::Timer { id, format }) => (id, format),
                _ => (None, sp_model::TimerFormat::Automatic),
            };
            crate::links::timer_value(id, format, &overlay.timers)
        }
        NOTES => {
            let lines = match link {
                Some(TextLink::Notes { lines }) => lines,
                _ => 0,
            };
            now.and_then(|now| now.notes.as_deref())
                .filter(|notes| !notes.trim().is_empty())
                .map(|notes| crate::links::first_lines(notes, lines))
        }
        TITLE => about.title.clone(),
        GROUP => about.group.clone().filter(|group| !group.trim().is_empty()),
        NEXT_LABEL => next.map(|_| t("tools.stage.next_word", "NEXT").to_owned()),
        MESSAGE => overlay.stage_message.clone().filter(|message| !message.trim().is_empty()),
        _ => None,
    }
}

/// Whether a live value that changed (by [`sp_model::values::name_key`]) is shown by the layout
/// itself or in its words now or next.
pub fn value_changes(
    layout: &ThemeTemplate,
    now: Option<&Slide>,
    next: Option<&Slide>,
    changed: &std::collections::HashSet<String>,
) -> bool {
    objects(layout).iter().filter(|object| !object.hidden && object.opacity > 0.0).any(|object| match item_of(object) {
        Some(NOW) => now.is_some_and(|slide| {
            crate::links::words_value_changes(slide, object.shows.songs, object.shows.bible, changed)
                || slide.objects.iter().any(|own| {
                    matches!(own.link, Some(TextLink::NextSlide { .. }))
                        && crate::links::value_changes(own, next, changed)
                })
        }),
        Some(NEXT) => {
            let (songs, bible) = match object.link {
                Some(TextLink::NextSlide { songs, bible }) => (songs, bible),
                _ => (StageWords::All, StageWords::All),
            };
            next.is_some_and(|slide| crate::links::words_value_changes(slide, songs, bible, changed))
        }
        _ => crate::links::value_changes(object, next, changed),
    })
}

/// What the stage shows as the words now and the next ones, at this point in the live slide's clicks: the
/// words on the screens, and the next ones to come: only those the next press brings (or the first after it
/// that brings any), and when no more come on this slide the first words of the slide after it (`next`).
pub fn at_step<'a>(
    now: Option<&'a Slide>,
    next: Option<&'a Slide>,
    clock: sp_model::BuildClock,
) -> (Option<Cow<'a, Slide>>, Option<Cow<'a, Slide>>) {
    let one_on = now.and_then(|now| now.words_next(clock)).map(Cow::Owned);
    let next = one_on.or_else(|| {
        let next = next?;
        // (The same slide once more, as a chorus sung twice, stays as it is.)
        let same = now.filter(|now| now.id == next.id);
        Some(same.map_or_else(|| next.first_words(), |now| now.words_in(clock)))
    });
    (now.map(|now| now.words_in(clock)), next)
}

/// The stage screen's picture as a slide: the layout's objects, back first, each item showing
/// what it shows now (the time, the words on screen now, the next slide's words, a timer, the
/// slide's notes, the song's title and group, the stage message); an item with nothing to show
/// is hidden, box and fill and all (it is still on the slide, so the layout's copy of it, drawn
/// behind a slide's objects, is not drawn either). Words in two languages are drawn apart, a
/// block for each ([`apart`]). Linked words of the layout's own (the date, say) are filled in too,
/// and so are those in the words on screen now and the next, as the screens show them (the time,
/// a timer's time now), never the words a box keeps (`[Clock]`, `[Timer: name]` in an older box).
pub fn slide(
    now: Option<&Slide>,
    next: Option<&Slide>,
    overlay: &crate::output::Overlay,
    about: &About,
    layout: &ThemeTemplate,
) -> Slide {
    slide_at(now, next, overlay, about, layout, crate::clock::Reading::now(overlay.clock_12))
}

fn slide_at(
    now: Option<&Slide>,
    next: Option<&Slide>,
    overlay: &crate::output::Overlay,
    about: &About,
    layout: &ThemeTemplate,
    clock: crate::clock::Reading,
) -> Slide {
    let values = crate::links::Values {
        timers: &overlay.timers,
        live_values: Some(&overlay.live_values),
        clock,
        title: about.title.as_deref(),
        group: about.group.as_deref(),
        next,
        stage_message: overlay.stage_message.as_deref(),
        copyright: overlay.copyright.as_deref(),
    };
    // The next slide's own Next Slide and Group are of the slide after it, which the stage
    // doesn't know: they show nothing.
    let after_next = crate::links::Values { next: None, group: None, ..values };
    let now_filled = now.map(|now| crate::links::fill(now, &values));
    let next_filled = next.map(|next| crate::links::fill(next, &after_next));
    let (now, next) = (now_filled.as_deref(), next_filled.as_deref());
    let empty = Slide::new(Vec::new());
    let mut shown = Vec::new();
    for object in objects(layout).iter() {
        let mut object = object.clone();
        match item_of(&object).filter(|_| !object.hidden) {
            Some(CLOCK) => {
                if let Some(TextLink::Clock { format }) = object.link {
                    object.set_text(&clock.text(format));
                }
            }
            Some(item) => {
                let blocks = item_blocks(item, &object, now, next, overlay, about);
                if let Some(blocks) = blocks.as_ref().filter(|blocks| blocks.len() > 1) {
                    shown.extend(apart(&object, blocks, layout));
                    continue;
                }
                object.hidden = blocks.is_none();
                object.set_text(blocks.and_then(|blocks| blocks.into_iter().next()).as_deref().unwrap_or_default());
                // The stage message stands out in red, unless its box has a fill of its own.
                if item == MESSAGE && object.fill.is_none() {
                    object.fill = Some(Rgba::rgb(190, 30, 30));
                }
            }
            None => crate::links::fill_object(&mut object, now.unwrap_or(&empty), &values),
        }
        shown.push(object);
    }
    Slide { template: Some(layout.id), ..Slide::new(shown) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sp_model::BIBLE_TEMPLATE;

    /// Which words of a song's slide and of a Bible passage's a box showing a slide's words shows,
    /// to set, as the inspector's Songs and Bible rows set them: a box linked to the next slide
    /// (a stage's next words too), or the stage's words now, which no link shows, so they keep
    /// the choice in `shows`. `None` for any other object.
    pub(super) fn words_choice(object: &mut Object) -> Option<(&mut StageWords, &mut StageWords)> {
        if item_of(object) == Some(NOW) {
            return Some((&mut object.shows.songs, &mut object.shows.bible));
        }
        match &mut object.link {
            Some(TextLink::NextSlide { songs, bible }) => Some((songs, bible)),
            _ => None,
        }
    }

    /// Never what is still to come, so the speaker doesn't take it for what the room sees.
    #[test]
    fn the_stage_goes_along_with_the_clicks() {
        use sp_model::{BuildEffect, Moment, MomentPart, Role};
        let comes = |click, line| Moment {
            click,
            leaves: false,
            part: MomentPart::Paragraphs(line, line),
            effect: BuildEffect::Dissolve,
            direction: sp_model::Direction::default(),
            seconds: 0.5,
            after: 0.0,
        };
        let slide = |words: &str, moments: Vec<Moment>| {
            let mut object = Object::text(Role::primary(), words);
            object.moments = moments;
            Slide::new(vec![object])
        };
        let first = slide("One\nTwo", vec![comes(1, 0), comes(2, 1)]);
        let second = slide("Three\nFour", vec![comes(1, 0), comes(2, 1)]);
        let plain = slide("Five\nSix", Vec::new());
        let said = |now: &Slide, next: Option<&Slide>, step| {
            let words = |slide: Option<Cow<Slide>>| slide.map(|slide| slide.texts()[0].1.clone());
            let (now, next) = at_step(Some(now), next, sp_model::BuildClock::settled(step));
            (words(now).unwrap_or_default(), words(next))
        };
        let is = |now: &str, next: &str| (now.to_owned(), Some(next.to_owned()));
        assert_eq!(said(&first, Some(&second), 0), is("", "One"));
        assert_eq!(said(&first, Some(&second), 1), is("One", "Two"), "not what is there already");
        assert_eq!(said(&first, Some(&second), 2), is("One\nTwo", "Three"), "the first words it gets");
        assert_eq!(said(&first, None, 1), is("One", "Two"), "the last slide too");
        assert_eq!(said(&first, None, 2), ("One\nTwo".to_owned(), None));
        assert_eq!(said(&plain, Some(&plain), 0), is("Five\nSix", "Five\nSix"));
        assert_eq!(said(&first, Some(&first), 2), is("One\nTwo", "One\nTwo"), "the same slide sung again");
        let at_once = Slide { all_at_once: true, ..first.clone() };
        assert_eq!(said(&at_once, Some(&plain), 0), is("One\nTwo", "Five\nSix"));
    }

    /// A stage layout's VoxLive live display never gives its paid address; a free page does.
    #[test]
    fn a_stage_voxlive_display_never_gives_its_address() {
        let paid = Object::web("https://voxlive.app/listen/grace/screen/abc2345".to_owned());
        let free = Object::web("https://example.org/welcome".to_owned());
        let said = describe(&paid, &[]);
        assert!(!said.contains("abc2345") && !said.contains("/listen/") && said.contains("VoxLive"), "{said}");
        assert_eq!(describe(&free, &[]), "a web page (https://example.org/welcome)");
    }

    #[test]
    fn voxlive_demo_is_labelled_on_stage() {
        let demo = Object::web("https://voxlive.app/listen/grace/screen/abc2345?demo=1".to_owned());
        assert_eq!(describe(&demo, &[]), "VoxLive's live display (voxlive.app, address not shown)");
    }

    /// Whether `words` are a time (any form) of a timer that started at `from` seconds and has
    /// counted down for at most half a minute since: wide enough for a loaded computer.
    pub(super) fn counting_down_from(words: Option<&str>, from: u32) -> bool {
        words.and_then(crate::timers::parse_clock).is_some_and(|left| left <= from && left + 30 >= from)
    }

    #[test]
    fn a_stage_layouts_file_that_cant_be_read_is_kept_aside_and_never_saved_over() {
        let good = serde_json::to_string_pretty(&builtin_layouts()).unwrap();
        crate::whole_file::tests::check_loader(
            "stage-layouts.json",
            crate::whole_file::What::StageLayouts,
            good.as_bytes(),
            |path| load_layouts_from(path).1,
            |path| crate::whole_file::tests::written(layouts_to_save_at(path.to_owned(), &[], true)),
        );
    }

    /// Draws a stage screen and saves it where `STAGE_PNG` says, to look at: a song in two
    /// languages in the first layout. With `STAGE_BIBLE_PNG` too, a passage in two translations
    /// there, its words now and next words set to a song's main language and every translation
    /// (GitHub #3). Run by hand:
    /// `STAGE_PNG=/tmp/stage.png cargo test -p sp-app stage_picture -- --ignored`.
    #[test]
    #[ignore = "needs a GPU, and is for looking at"]
    fn stage_picture() {
        use sp_render::vello::util::RenderContext;
        use sp_render::{Fonts, Painter, build_scene, read_pixels, target_texture, wgpu};
        let Ok(path) = std::env::var("STAGE_PNG") else { return };
        let song = sp_model::parse_song_text(
            "S",
            "We lift our voices, we lift our hands\nWe sing together across the lands\n--\nМы поднимаем голоса и руки\n\nOne song, one heart\n--\nОдна песня, одно сердце\n",
        );
        let (w, h) = (1920, 1080);
        let mut cx = RenderContext::new();
        let id = pollster::block_on(cx.device(None)).expect("a GPU");
        let (device, queue) = (&cx.devices[id].device, &cx.devices[id].queue);
        let mut painter = Painter::new(device).expect("painter");
        let mut save = |slides: &sp_model::Presentation, layout: &ThemeTemplate, path: &str| {
            let built = slide(
                slides.slide(0).map(|(_, s)| s),
                slides.slide(1).map(|(_, s)| s),
                &crate::output::Overlay::default(),
                &About::default(),
                layout,
            );
            let scene = build_scene(&mut Fonts::new(), Some(&built), &theme_for(layout), w, h).scene;
            let texture = target_texture(device, w, h);
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            painter.paint(device, queue, &scene, &view, w, h).expect("paint");
            let pixels = read_pixels(device, queue, &texture).expect("read back");
            let mut png = png::Encoder::new(std::fs::File::create(path).expect("file"), w, h);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header().and_then(|mut writer| writer.write_image_data(&pixels)).expect("png");
        };
        save(&song, &builtin_layouts()[0], &path);
        if let Ok(path) = std::env::var("STAGE_BIBLE_PNG") {
            let mut shelf = crate::bible::Shelf::shipped();
            let mut row = |id: &str, verse: Role, reference: Role| crate::bible::RowChoice {
                bible: shelf.get(shelf.position(id).expect("a shipped Bible")).expect("it reads"),
                verse: Some(verse),
                reference: Some(reference),
            };
            let rows = [
                row("syn", Role::primary(), Role::reference()),
                row("kjv", Role::translation(), Role::translation_reference()),
            ];
            let options = crate::bible::BibleOptions::default();
            let passage = crate::bible::build_passage(
                "John 3:16-17",
                &rows,
                &options,
                Some(BIBLE_TEMPLATE),
                &mut crate::passage_split::Asking::nothing(),
            )
            .expect("the passage");
            let mut layout = builtin_layouts().remove(0);
            for (songs, _) in layout.objects.iter_mut().filter_map(words_choice) {
                *songs = StageWords::Main;
            }
            save(&passage, &layout, &path);
        }
    }

    /// How long the screens' thread takes to draw a stage screen, with and without a picture of
    /// the audience screen on it, as it draws them: the stage's scene built (the audience's
    /// scene taken from its window, as a copy), painted at 1920 × 1080, and waited for until the
    /// GPU has finished. Prints the figures. Run by hand:
    /// `cargo test -p sp-app stage_drawing_time -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a GPU, and is for measuring"]
    fn stage_drawing_time() {
        use sp_render::vello::util::RenderContext;
        use sp_render::{Fonts, Layers, Painter, build_layers, target_texture, wgpu};
        let song = sp_model::parse_song_text(
            "S",
            "We lift our voices, we lift our hands\nWe sing together across the lands\n--\nМы поднимаем голоса и руки\nМы поём вместе по всей земле\n\nOne song, one heart\n--\nОдна песня, одно сердце\n",
        );
        let (now, next) = (song.slide(0).map(|(_, s)| s), song.slide(1).map(|(_, s)| s));
        let (w, h) = (1920, 1080);
        let mut cx = RenderContext::new();
        let id = pollster::block_on(cx.device(None)).expect("a GPU");
        let (device, queue) = (&cx.devices[id].device, &cx.devices[id].queue);
        let mut painter = Painter::new(device).expect("painter");
        let mut fonts = Fonts::new();
        let texture = target_texture(device, w, h);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        // The audience screen: the song's slide over a photograph-like picture, as its window
        // holds it.
        let pixels: Vec<u8> =
            (0..w * h).flat_map(|i| [(i % 251) as u8, (i % 241) as u8, (i % 239) as u8, 255]).collect();
        let media = sp_render::Picture::from_rgba(w, h, pixels).expect("a picture");
        let audience_theme = Theme::builtin();
        let audience = build_layers(
            &mut fonts,
            &Layers { media: Some(&media), slide: now, ..Default::default() },
            &audience_theme,
            w,
            h,
        )
        .scene;
        let screen = Uuid::from_u128(1);
        let plain = builtin_layouts().remove(0);
        let mut with_picture = plain.clone();
        let mut object = Object::screen(Some(screen));
        object.frame = Some(SlideRect { x: 1240.0, y: 130.0, w: 640.0, h: 360.0 });
        with_picture.objects.push(object);
        let overlay = crate::output::Overlay::default();
        let mut draw = |layout: &ThemeTemplate, picture: bool| {
            let started = std::time::Instant::now();
            let stage = slide(now, next, &overlay, &About::default(), layout);
            let theme = theme_for(layout);
            let pictures = if picture {
                vec![sp_render::ScreenPicture { screen, scene: audience.clone(), width: w, height: h }]
            } else {
                Vec::new()
            };
            let layers = Layers { slide: Some(&stage), ..Default::default() };
            let scene =
                sp_render::with_screen_pictures(pictures, || build_layers(&mut fonts, &layers, &theme, w, h)).scene;
            let built = started.elapsed();
            painter.paint(device, queue, &scene, &view, w, h).expect("paint");
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            (built, started.elapsed())
        };
        // Taken in turns, so a busy computer slows both alike.
        let rounds = 300;
        let mut sums = [(std::time::Duration::ZERO, std::time::Duration::ZERO); 2];
        for round in 0..rounds + 20 {
            for (at, (layout, picture)) in [(&plain, false), (&with_picture, true)].into_iter().enumerate() {
                let (built, total) = draw(layout, picture);
                if round >= 20 {
                    sums[at].0 += built;
                    sums[at].1 += total;
                }
            }
        }
        for (name, (built, total)) in ["without", "with"].into_iter().zip(sums) {
            println!(
                "stage screen {name} a screen picture: {:.2} ms each ({:.2} ms building the scene), over {rounds}",
                total.as_secs_f64() * 1000.0 / f64::from(rounds),
                built.as_secs_f64() * 1000.0 / f64::from(rounds)
            );
        }
    }

    #[test]
    fn a_stage_screen_shows_the_time_the_words_now_and_the_next_words() {
        let song = sp_model::parse_song_text("S", "One\n--\nОдин\n\nTwo\n");
        let (now, next) = (song.slide(0).unwrap().1, song.slide(1).unwrap().1);
        let none = About::default();
        let layout = &builtin_layouts()[0];
        let built = slide(Some(now), Some(next), &crate::output::Overlay::default(), &none, layout);
        let text = |role: &str| {
            built
                .objects
                .iter()
                .find(|o| o.role == Some(Role(role.to_owned())))
                .and_then(|o| o.as_text())
                .map(str::to_owned)
        };
        // The words now in their two languages, each a block of its own, the main words first.
        let now_words: Vec<&str> =
            built.objects.iter().filter(|o| o.role == Some(Role(NOW.to_owned()))).filter_map(|o| o.as_text()).collect();
        assert_eq!(now_words, ["One", "Один"]);
        assert_eq!(text(NEXT).as_deref(), Some("Two"));
        assert!(text(CLOCK).is_some_and(|time| time.contains(':')));
        // Nothing on screen and nothing next: only the time.
        assert_eq!(
            slide(None, None, &crate::output::Overlay::default(), &none, layout)
                .objects
                .iter()
                .filter(|o| !o.hidden)
                .count(),
            1
        );
        // A running timer and a stage message show too.
        let mut timer = crate::timers::Timer::new("Sermon".to_owned());
        timer.start(std::time::Instant::now());
        let overlay = crate::output::Overlay {
            timers: vec![timer],
            stage_message: Some("Wrap up".to_owned()),
            ..crate::output::Overlay::default()
        };
        let with = slide(None, None, &overlay, &none, layout);
        let timer_words = with.objects.iter().find(|o| item_of(o) == Some(TIMER)).and_then(Object::as_text);
        assert!(counting_down_from(timer_words, 300), "its time alone, no name: {timer_words:?}");
        assert!(!with.objects.iter().any(|o| o.as_text().is_some_and(|t| t.contains("Sermon"))));
        assert!(with.objects.iter().any(|o| o.as_text() == Some("Wrap up") && o.fill.is_some()));
        // Every box the slide uses is in the first layout.
        let theme = theme_for(&builtin_layouts()[0]);
        for object in &built.objects {
            assert!(theme.templates[0].style_for(object.role.as_ref().unwrap()).is_some());
        }
    }

    #[test]
    fn layouts_show_notes_title_and_group_and_a_screen_falls_back_to_the_first() {
        let mut song = sp_model::parse_song_text("S", "[Chorus]\nOne\n");
        song.groups[0].slides[0].notes = Some("Key change".to_owned());
        let now = song.slide(0).unwrap().1;
        let about = About { title: Some("Song".to_owned()), group: Some("Chorus".to_owned()) };
        let rect = SlideRect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
        let everything = ThemeTemplate {
            id: Uuid::new_v4(),
            name: "All".to_owned(),
            objects: Vec::new(),
            in_front: Vec::new(),
            songs: true,
            bible: false,
            free_form: false,
            boxes: ITEMS
                .iter()
                .map(|(role, _, _)| item_box(role, rect, 40.0, Rgba::WHITE, Align::Center, VAlign::Middle))
                .collect(),
        };
        let built = slide(Some(now), None, &crate::output::Overlay::default(), &about, &everything);
        for (role, words) in [(NOTES, "Key change"), (TITLE, "Song"), (GROUP, "Chorus")] {
            assert!(built.objects.iter().any(|o| o.role == Some(Role(role.to_owned())) && o.as_text() == Some(words)));
        }
        // A layout without a box for an item leaves it out, rather than drawing it in its first box.
        let words_only = &builtin_layouts()[1];
        let mut timer = crate::timers::Timer::new("Sermon".to_owned());
        timer.start(std::time::Instant::now());
        let overlay = crate::output::Overlay { timers: vec![timer], ..crate::output::Overlay::default() };
        let trimmed = slide(Some(now), None, &overlay, &about, words_only);
        assert!(trimmed.objects.iter().all(|o| words_only.style_for(o.role.as_ref().unwrap()).is_some()));
        assert!(!trimmed.objects.iter().any(|o| o.role == Some(Role(TIMER.to_owned()))));
        // Each built-in layout has a box only for items it knows, each item at most once.
        let layouts = builtin_layouts();
        for layout in &layouts {
            for (index, item) in layout.boxes.iter().enumerate() {
                assert!(ITEMS.iter().any(|(role, _, _)| *role == item.role.0), "{}", item.role.0);
                assert!(layout.boxes[index + 1..].iter().all(|other| other.role != item.role));
            }
        }
        assert_eq!(layout_for(&layouts, Some(layouts[2].id)).name, "Words and Notes");
        assert_eq!(layout_for(&layouts, Some(Uuid::new_v4())).id, layouts[0].id);
        assert_eq!(layout_for(&[], None).id, layouts[0].id);
        let made = new_layout("Mine".to_owned());
        assert_ne!(made.id, layouts[0].id);
        assert_eq!(
            serde_json::from_str::<Vec<ThemeTemplate>>(&serde_json::to_string(&layouts).unwrap()).unwrap(),
            layouts
        );
    }
}

/// Stage layouts as objects: old layouts, the editor's work on them, and screen pictures.
#[cfg(test)]
mod object_tests {
    use super::tests::{counting_down_from, words_choice};
    use super::*;
    use crate::editor::EditDraft;
    use crate::screens::{Output, Screen};
    use sp_model::BIBLE_TEMPLATE;

    /// The stage layouts as the app saved them before items were objects (the four built in
    /// and one changed by hand, with a shape behind and the stage message moved to the back of
    /// its boxes), written by that version's own code.
    const SAVED_BEFORE: &str = include_str!("testdata/stage-layouts-before-objects.json");

    /// What that version's stage screens were given for each of those layouts, with a slide on
    /// screen and one next, then with neither: each item's role, words and fill, in the order
    /// drawn. Taken from that version's `slide`; the time and the timer's count stand as TIME
    /// and TIMER. That version drew the timer's name before its time ("Sermon  TIMER"); a timer
    /// item now draws its time alone, and that is all that differs.
    const SHOWN_BEFORE: &str = r#"Words and Next: clock=TIME/None | timer=Some("TIMER")/None | now=Some("One\nОдин")/None | next-label=Some("NEXT")/None | next=Some("Two")/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
Words and Next: clock=TIME/None | timer=Some("TIMER")/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
Words Only: clock=TIME/None | now=Some("One\nОдин")/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
Words Only: clock=TIME/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
Words and Notes: clock=TIME/None | now=Some("One\nОдин")/None | notes=Some("Key change")/None | group=Some("Chorus")/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
Words and Notes: clock=TIME/None | group=Some("Chorus")/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
Clock and Timer: clock=TIME/None | timer=Some("TIMER")/None | song-title=Some("Song")/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
Clock and Timer: clock=TIME/None | timer=Some("TIMER")/None | song-title=Some("Song")/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
Band: clock=TIME/None | timer=Some("TIMER")/None | now=Some("One\nОдин")/None | notes=Some("Key change")/None | next-label=Some("NEXT")/None | next=Some("Two")/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
Band: clock=TIME/None | timer=Some("TIMER")/None | stage-message=Some("Wrap up")/Some(Rgba { r: 190, g: 30, b: 30, a: 255 })"#;

    fn song() -> sp_model::Presentation {
        let mut song = sp_model::parse_song_text("S", "[Chorus]\nOne\n--\nОдин\n\nTwo\n");
        song.groups[0].slides[0].notes = Some("Key change".to_owned());
        song
    }

    fn overlay() -> crate::output::Overlay {
        let mut timer = crate::timers::Timer::new("Sermon".to_owned());
        timer.start(std::time::Instant::now());
        crate::output::Overlay { timers: vec![timer], stage_message: Some("Wrap up".to_owned()), ..Default::default() }
    }

    fn about() -> About {
        About { title: Some("Song".to_owned()), group: Some("Chorus".to_owned()) }
    }

    /// One line of what a stage slide shows, as `SHOWN_BEFORE` has it.
    fn line(name: &str, shown: &Slide) -> String {
        let parts: Vec<String> = shown
            .objects
            .iter()
            .filter(|object| item_of(object).is_some() && !object.hidden)
            .map(|object| {
                let role = &object.role.as_ref().expect("an item").0;
                let words = match object.as_text() {
                    Some(text) if role == CLOCK && text.contains(':') => "TIME".to_owned(),
                    Some(text) if role == TIMER && counting_down_from(Some(text), 300) => {
                        format!("{:?}", Some("TIMER"))
                    }
                    other => format!("{other:?}"),
                };
                format!("{role}={words}/{:?}", object.fill)
            })
            .collect();
        format!("{name}: {}", parts.join(" | "))
    }

    #[test]
    fn layouts_saved_before_items_were_objects_open_and_look_the_same() {
        let saved: Vec<ThemeTemplate> = serde_json::from_str(SAVED_BEFORE).unwrap();
        let loaded = read_layouts(SAVED_BEFORE).expect("they read");
        assert_eq!(loaded.len(), saved.len());
        let song = song();
        let (now, next) = (song.slide(0).unwrap().1, song.slide(1).unwrap().1);
        let mut lines = Vec::new();
        for (was, layout) in saved.iter().zip(&loaded) {
            // Nothing the file had is lost or changed: its boxes, its other objects, its id.
            assert_eq!((&layout.id, &layout.name, &layout.boxes), (&was.id, &was.name, &was.boxes));
            assert_eq!(&layout.objects[..was.objects.len()], &was.objects[..]);
            // Each item is an object in its box's place, with its box's whole look.
            let theme = theme_for(layout);
            for style in &was.boxes {
                let made: Vec<&Object> =
                    layout.objects.iter().filter(|o| o.role.as_ref() == Some(&style.role)).collect();
                assert_eq!(made.len(), 1, "{}", style.role.0);
                assert_eq!(made[0].frame, Some(style.rect));
                let drawn = theme.text_style(made[0].role.as_ref(), made[0].text_style().unwrap()).unwrap();
                assert_eq!(&drawn, style, "{} is drawn with its box's look", style.role.0);
            }
            for (on, after) in [(Some(now), Some(next)), (None, None)] {
                let shown = slide(on, after, &overlay(), &about(), layout);
                // The layout's own shape is drawn behind every item, as it was.
                if let Some(shape) = was.objects.first() {
                    assert_eq!(shown.objects[0], *shape);
                }
                lines.push(line(&layout.name, &shown));
            }
        }
        // Read again, they are the same: the ids made for the items stay put.
        assert_eq!(read_layouts(SAVED_BEFORE).unwrap(), loaded);
        // They show what they showed then, but for the words now in two languages, which since
        // dev.33 are a block for each language instead of one (GitHub #3).
        let apart = r#"now=Some("One")/None | now=Some("Один")/None"#;
        assert_eq!(lines.join("\n"), SHOWN_BEFORE.replace(r#"now=Some("One\nОдин")/None"#, apart));
        // Every item made of the file shows every language of a song and of a passage, as then.
        for object in loaded.iter().flat_map(|layout| &layout.objects) {
            assert!(chosen(object).is_none_or(|words| words == (StageWords::All, StageWords::All)));
        }
        // The built-in layouts are those, with their items as objects, and since then set in the
        // default typeface (the file names the one they were set in, and keeps it above).
        for (made, was) in builtin_layouts().iter().zip(&saved) {
            let mut was = was.clone();
            was.boxes.iter_mut().for_each(|style| style.font_family = sp_model::DEFAULT_FONT_FAMILY.to_owned());
            assert_eq!(made.boxes, was.boxes);
            assert_eq!(normalized(&was), *made);
        }
    }

    /// A draft of a layout, as the Edit view makes one, and the theme it works with.
    fn draft_of(layout: &ThemeTemplate) -> (EditDraft, Theme) {
        let mut draft = EditDraft::of_slide(as_slide(layout), 0);
        draft.at.presentation = STAGE_SLOT;
        draft.keeps_roles = true;
        (draft, editor_theme(layout))
    }

    fn object<'a>(layout: &'a ThemeTemplate, role: &str) -> &'a Object {
        layout.objects.iter().find(|o| o.role.as_ref().is_some_and(|r| r.0 == role)).unwrap()
    }

    fn drawn_look(layout: &ThemeTemplate, role: &str) -> BoxStyle {
        let object = object(layout, role);
        theme_for(layout).text_style(object.role.as_ref(), object.text_style().unwrap()).unwrap()
    }

    /// The look an object's words are drawn with under `theme` (the stage editor's, or a stage
    /// screen's), as size, weight, colour, alignment and vertical alignment.
    fn words_look(theme: &Theme, object: &Object) -> (f32, u16, Rgba, Align, VAlign) {
        let look = theme.text_style(object.role.as_ref(), object.text_style().expect("words")).expect("drawn");
        (look.size, look.weight, look.fill, look.align, look.valign)
    }

    /// Each kind of stage box starts with a look of its own: an item its box's look in the first
    /// built-in layout that shows it, whole, as that layout's object keeps it; a box linked to
    /// what no item shows the plain stage look at 72 points; words of the layout's own the plain
    /// stage look, as Add › Text gives them.
    #[test]
    fn each_kind_of_stage_box_starts_with_a_look_of_its_own() {
        let (white, grey, yellow, green) =
            (Rgba::WHITE, Rgba::rgb(140, 140, 140), Rgba::rgb(255, 200, 60), Rgba::rgb(120, 220, 140));
        let (centre, left, right, middle, top) =
            (Align::Center, Align::Left, Align::Right, VAlign::Middle, VAlign::Top);
        let looks = [
            (NOW, (110.0, 700, white, centre, middle)),
            (NEXT, (64.0, 700, yellow, centre, top)),
            (NEXT_LABEL, (34.0, 600, grey, left, middle)),
            (CLOCK, (64.0, 700, white, right, middle)),
            (TIMER, (64.0, 700, green, left, middle)),
            (NOTES, (56.0, 700, yellow, left, top)),
            (TITLE, (56.0, 700, grey, centre, middle)),
            (GROUP, (56.0, 700, grey, left, middle)),
            (MESSAGE, (64.0, 700, white, centre, middle)),
        ];
        assert_eq!(looks.map(|(item, _)| item), ITEMS.map(|(item, _, _)| item), "every item has one");
        for (item, expected) in looks {
            let linked = item_link(item, &StageShows::default()).is_some();
            let look = starting_look(Some(item), linked);
            let drawn = look.over(&base_box());
            assert_eq!((drawn.size, drawn.weight, drawn.fill, drawn.align, drawn.valign), expected, "{item}");
            assert_eq!(drawn.font_family, sp_model::DEFAULT_FONT_FAMILY, "{item}");
            // Whole, as a built-in layout's object keeps it, so it looks so over any box.
            assert_eq!(look, TextStyle::all(&drawn), "{item}");
        }
        // A box linked to the date, the slide's label or the copyright line.
        let linked = starting_look(None, true).over(&base_box());
        assert_eq!((linked.size, linked.weight, linked.fill, linked.align), (72.0, 700, white, centre));
        // Words of the layout's own.
        assert!(starting_look(None, false).is_default());
    }

    /// A box added to a layout starts with its kind's look, in the middle of the stage, 800 by
    /// 200: in the editor, saved, on the stage and opened again. A timer added to a layout that
    /// had none is given a box with the built-in timer's least size too.
    #[test]
    fn a_box_added_to_a_stage_layout_has_its_kinds_look_in_the_editor_and_on_the_stage() {
        // Words Only: a clock and the stage message, and no timer.
        let layout = builtin_layouts().remove(1);
        let timer_role = Role(TIMER.to_owned());
        assert!(layout.style_for(&timer_role).is_none());
        let (mut draft, theme) = draft_of(&layout);
        let clock = crate::stage_editor::item_object(CLOCK);
        let timer = crate::stage_editor::item_object(TIMER);
        let date = crate::stage_editor::linked_object(TextLink::Date, "Date".to_owned());
        let ids = [clock.id, timer.id, date.id];
        [clock, timer, date].into_iter().for_each(|object| draft.add(object));
        let (white, green) = (Rgba::WHITE, Rgba::rgb(120, 220, 140));
        let expected = [
            (64.0, 700, white, Align::Right, VAlign::Middle),
            (64.0, 700, green, Align::Left, VAlign::Middle),
            (72.0, 700, white, Align::Center, VAlign::Middle),
        ];
        let middle = SlideRect { x: 560.0, y: 440.0, w: 800.0, h: 200.0 };
        let find = |objects: &[Object], id: Uuid| objects.iter().find(|o| o.id == id).cloned().expect("kept");
        for (id, look) in ids.into_iter().zip(expected) {
            let object = find(&draft.slide.objects, id);
            assert_eq!(object.frame, Some(middle));
            assert_eq!(words_look(&theme, &object), look, "in the editor");
        }
        let saved = with_slide(&layout, &draft.slide);
        let stage = theme_for(&saved);
        for (id, look) in ids.into_iter().zip(expected) {
            assert_eq!(words_look(&stage, &find(&saved.objects, id)), look, "on the stage");
        }
        let built_in = builtin_layouts().remove(0);
        let least = |layout: &ThemeTemplate| layout.style_for(&timer_role).expect("a timer box").min_size;
        assert_eq!(least(&saved), least(&built_in));
        let (reopened, theme) = draft_of(&saved);
        for (id, look) in ids.into_iter().zip(expected) {
            assert_eq!(words_look(&theme, &find(&reopened.slide.objects, id)), look, "opened again");
        }
    }

    /// A layout saved before each kind had a look of its own, with a clock and a date box added
    /// then (the plain stage look at 72 points): read, its objects are as the file has them, and
    /// drawn as they were; opened in the editor and saved again unchanged, still so.
    #[test]
    fn a_stage_layout_saved_before_loads_and_draws_its_added_boxes_as_they_were() {
        let text = include_str!("testdata/stage-layouts-added-before.json");
        let file: Vec<ThemeTemplate> = serde_json::from_str(text).expect("it parses");
        let loaded = read_layouts(text).expect("it reads");
        assert_eq!(loaded, file.iter().map(normalized).collect::<Vec<_>>());
        let layout = &loaded[0];
        assert_eq!(layout.objects, file[0].objects, "nothing is given a new look");
        let plain = (72.0, 700, Rgba::WHITE, Align::Center, VAlign::Middle);
        let ids = [Uuid::from_u128(0xe001), Uuid::from_u128(0xe002)];
        let find = |objects: &[Object], id: Uuid| objects.iter().find(|o| o.id == id).cloned().expect("kept");
        for id in ids {
            assert_eq!(words_look(&theme_for(layout), &find(&layout.objects, id)), plain, "on the stage");
        }
        let (draft, theme) = draft_of(layout);
        let again = with_slide(layout, &draft.slide);
        for id in ids {
            assert_eq!(words_look(&theme, &find(&draft.slide.objects, id)), plain, "in the editor");
            assert_eq!(words_look(&theme_for(&again), &find(&again.objects, id)), plain, "saved again");
        }
    }

    #[test]
    fn stage_objects_move_resize_line_up_restack_and_undo_as_slide_objects_do() {
        let first = builtin_layouts().remove(0);
        let mut layout = first.clone();
        // Taken into the editor and straight back, a layout is unchanged.
        let (mut draft, theme) = draft_of(&layout);
        assert_eq!(with_slide(&layout, &draft.slide), layout);
        let clock = object(&layout, CLOCK).clone();
        let frame = clock.frame.unwrap();
        let look_before = drawn_look(&layout, CLOCK);
        // A press on the clock picks it; a drag moves it, as one undo step.
        let centre = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
        draft.press(&theme, centre, 8.0, false);
        assert_eq!(draft.selected, Some(clock.id));
        draft.drag_to((centre.0 - 300.0, centre.1 + 200.0), false, false);
        draft.release();
        layout = with_slide(&layout, &draft.slide);
        let moved = SlideRect { x: frame.x - 300.0, y: frame.y + 200.0, ..frame };
        assert_eq!(object(&layout, CLOCK).frame, Some(moved));
        assert_eq!(layout.style_for(&Role(CLOCK.to_owned())).unwrap().rect, moved, "its box follows it");
        // Its bottom-right handle resizes it.
        let theme = editor_theme(&layout);
        let corner = (moved.x + moved.w, moved.y + moved.h);
        draft.press(&theme, corner, 8.0, false);
        draft.drag_to((corner.0 + 40.0, corner.1 + 10.0), false, false);
        draft.release();
        layout = with_slide(&layout, &draft.slide);
        assert_eq!(object(&layout, CLOCK).frame.map(|f| (f.w, f.h)), Some((moved.w + 40.0, moved.h + 10.0)));
        // Lined up with the stage's right edge.
        assert!(draft.align_to_slide(&theme, 2));
        layout = with_slide(&layout, &draft.slide);
        let lined = object(&layout, CLOCK).frame.unwrap();
        assert_eq!(lined.x + lined.w, sp_model::SLIDE_WIDTH);
        // Brought to the front (it starts at the back): drawn last on the stage.
        assert_eq!(layout.objects[0].id, clock.id);
        let before = draft.slide.clone();
        assert!(draft.move_to_end_of_stack(true));
        draft.record_slide(before);
        layout = with_slide(&layout, &draft.slide);
        assert_eq!(layout.objects.last().map(|o| o.id), Some(clock.id));
        let shown = slide(None, None, &crate::output::Overlay::default(), &About::default(), &layout);
        assert_eq!(shown.objects.last().map(|o| o.id), Some(clock.id));
        // Made smaller and green: the stage draws it so, and its box follows.
        let before = draft.slide.clone();
        assert!(draft.restyle(&theme, |look| {
            look.size = 40.0;
            look.fill = sp_model::Rgba::rgb(0, 200, 0);
        }));
        draft.record_slide(before);
        layout = with_slide(&layout, &draft.slide);
        let drawn = drawn_look(&layout, CLOCK);
        assert_eq!((drawn.size, drawn.fill), (40.0, sp_model::Rgba::rgb(0, 200, 0)));
        assert_eq!(layout.style_for(&Role(CLOCK.to_owned())).unwrap().size, 40.0, "its box follows it");
        // Undo goes back a step at a time, the look included, to the layout as it was.
        while draft.undo() {
            layout = with_slide(&layout, &draft.slide);
        }
        assert_eq!(object(&layout, CLOCK).frame, Some(frame));
        assert_eq!(drawn_look(&layout, CLOCK), look_before);
        assert_eq!(layout, first, "everything is as it was");
    }

    #[test]
    fn stage_objects_are_duplicated_hidden_locked_and_deleted() {
        let layout = builtin_layouts().remove(0);
        let (mut draft, theme) = draft_of(&layout);
        let clock = object(&layout, CLOCK).id;
        // A copy of the clock is a second clock: both show the time.
        draft.select_only(Some(clock));
        let copies = draft.copied(&theme);
        draft.paste(&copies);
        let layout = with_slide(&layout, &draft.slide);
        let overlay = crate::output::Overlay::default();
        let shown = slide(None, None, &overlay, &About::default(), &layout);
        let clocks: Vec<&Object> = shown.objects.iter().filter(|o| o.role == Some(Role(CLOCK.to_owned()))).collect();
        assert_eq!(clocks.len(), 2);
        assert!(clocks.iter().all(|o| o.as_text().is_some_and(|t| t.contains(':'))));
        assert_eq!(layout.boxes.iter().filter(|b| b.role.0 == CLOCK).count(), 1, "one box, for older versions");
        // A hidden one is not drawn; a locked one is passed over by a click.
        let copy = draft.selected.unwrap();
        draft.slide.objects.iter_mut().find(|o| o.id == copy).unwrap().hidden = true;
        let layout = with_slide(&layout, &draft.slide);
        assert_eq!(
            slide(None, None, &overlay, &About::default(), &layout).objects.iter().filter(|o| !o.hidden).count(),
            1
        );
        let place = object(&layout, CLOCK).frame.unwrap();
        draft.slide.objects.iter_mut().find(|o| o.id == clock).unwrap().locked = true;
        assert_ne!(crate::editor::object_at(&draft.slide, &theme, (place.x + 5.0, place.y + 5.0), 0.0), Some(clock));
        // Deleting every clock takes its box too, so an older version shows none either.
        draft.slide.objects.retain(|o| o.role != Some(Role(CLOCK.to_owned())));
        let layout = with_slide(&layout, &draft.slide);
        assert!(layout.style_for(&Role(CLOCK.to_owned())).is_none());
        assert!(slide(None, None, &overlay, &About::default(), &layout).objects.iter().all(|o| o.hidden));
    }

    #[test]
    fn items_show_the_timer_clock_and_notes_they_are_set_to() {
        let mut layout = builtin_layouts().remove(2);
        let mut sermon = crate::timers::Timer::new("Sermon".to_owned());
        sermon.kind = crate::timers::Kind::Countdown { seconds: 30 * 60 };
        let mut walk_in = crate::timers::Timer::new("Walk in".to_owned());
        walk_in.start(std::time::Instant::now());
        let overlay = crate::output::Overlay { timers: vec![walk_in.clone(), sermon.clone()], ..Default::default() };
        let mut song = song();
        song.groups[0].slides[0].notes = Some("First\nSecond\nThird".to_owned());
        let now = song.slide(0).unwrap().1;
        let text = |layout: &ThemeTemplate, role: &str| {
            slide(Some(now), None, &overlay, &About::default(), layout)
                .objects
                .iter()
                .find(|o| o.role == Some(Role(role.to_owned())))
                .and_then(|o| o.as_text().map(str::to_owned))
        };
        // A timer item: the first running one, or the one it names, running or not; its time
        // alone, never its name.
        layout.objects.push(crate::stage_editor::item_object(TIMER));
        assert!(counting_down_from(text(&layout, TIMER).as_deref(), 300));
        layout.objects.last_mut().unwrap().link =
            Some(TextLink::Timer { id: Some(sermon.id), format: sp_model::TimerFormat::Automatic });
        assert_eq!(text(&layout, TIMER).as_deref(), Some("30:00"));
        assert!(
            !slide(Some(now), None, &overlay, &About::default(), &layout)
                .objects
                .iter()
                .any(|o| o.as_text().is_some_and(|t| t.contains("Sermon") || t.contains("Walk in")))
        );
        // Notes: all of them, or the first lines.
        assert_eq!(text(&layout, NOTES).as_deref(), Some("First\nSecond\nThird"));
        layout.objects.iter_mut().find(|o| o.role == Some(Role(NOTES.to_owned()))).unwrap().link =
            Some(TextLink::Notes { lines: 2 });
        assert_eq!(text(&layout, NOTES).as_deref(), Some("First\nSecond"));
        // The clock: twelve hours without seconds unless it says otherwise.
        let clock = text(&layout, CLOCK).unwrap();
        assert_eq!(clock.matches(':').count(), 1);
        let item = layout.objects.iter_mut().find(|o| o.role == Some(Role(CLOCK.to_owned()))).unwrap();
        item.link =
            Some(TextLink::Clock { format: Some(ClockFormat { hours: ClockHours::TwentyFourHour, seconds: true }) });
        let clock = text(&layout, CLOCK).unwrap();
        assert_eq!((clock.len(), clock.matches(':').count()), (8, 2), "{clock}");
        // Saved and read again, the settings stay; an object that has none writes none.
        let read: ThemeTemplate = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
        assert_eq!(read, layout);
        assert!(!serde_json::to_string(&builtin_layouts()).unwrap().contains("\"shows\""));
    }

    #[test]
    fn stage_clocks_migrate_and_draw_every_format() {
        // dev.33 kept the stage item's clock settings in Shows, with no link.
        let saved_before = r#"[{"id":"7374616765000000000000000000000a","name":"Band","boxes":[],
            "objects":[{"id":"00000000-0000-0000-0000-000000000001","name":"Clock","role":"clock",
            "frame":{"x":63.0,"y":71.0,"w":525.0,"h":130.0},"shows":{"hours_24":true,"seconds":true},
            "kind":"text","text":""}]}]"#;
        let frame = SlideRect { x: 63.0, y: 71.0, w: 525.0, h: 130.0 };
        let layout = builtin_layouts().remove(0);
        let time = jiff::civil::time(15, 4, 5, 0);
        let check = |layout: &ThemeTemplate, twelve, text, frame| {
            let clock = crate::clock::Reading { time, twelve };
            let picture = slide_at(None, None, &Default::default(), &About::default(), layout, clock);
            let clock = picture.objects.iter().find(|o| item_of(o) == Some(CLOCK)).unwrap();
            assert_eq!(clock.as_text(), Some(text));
            assert_eq!(clock.frame, Some(frame));
        };
        for (hours_24, seconds, text) in
            [(false, false, "3:04"), (false, true, "3:04:05"), (true, false, "15:04"), (true, true, "15:04:05")]
        {
            let mut older: serde_json::Value = serde_json::from_str(saved_before).unwrap();
            let shows = older[0]["objects"][0]["shows"].as_object_mut().unwrap();
            if !hours_24 {
                shows.remove("hours_24");
            }
            if !seconds {
                shows.remove("seconds");
            }
            let migrated = read_layouts(&older.to_string()).unwrap();
            check(&migrated[0], hours_24, text, frame);
            let saved = layouts_to_save_at("stage-layouts.json".into(), &migrated, hours_24);
            let saved = String::from_utf8((saved.content)()).unwrap();
            let read = read_layouts(&saved).unwrap();
            check(&read[0], hours_24, text, frame);
            assert_eq!(read, migrated);
        }
        let mut edited = as_slide(&layout);
        for (twelve, seconds, expected) in
            [(true, false, "3:04"), (true, true, "3:04:05"), (false, false, "15:04"), (false, true, "15:04:05")]
        {
            let clock = edited.objects.iter_mut().find(|o| item_of(o) == Some(CLOCK)).unwrap();
            clock.link = Some(TextLink::Clock { format: Some(ClockFormat { hours: ClockHours::Automatic, seconds }) });
            let frame = clock.frame.unwrap();
            let kept = with_slide(&layout, &edited);
            check(&kept, twelve, expected, frame);
        }
    }

    #[test]
    fn stage_clock_save_mirrors_its_format_for_dev_33() {
        for (hours, system_twelve, seconds, hours_24) in [
            (ClockHours::TwelveHour, false, false, false),
            (ClockHours::TwentyFourHour, true, true, true),
            (ClockHours::Automatic, true, true, false),
            (ClockHours::Automatic, false, false, true),
        ] {
            let mut layout = builtin_layouts().remove(0);
            let clock = layout.objects.iter_mut().find(|o| item_of(o) == Some(CLOCK)).unwrap();
            let link = TextLink::Clock { format: Some(ClockFormat { hours, seconds }) };
            clock.link = Some(link);
            let saved = layouts_to_save_at("stage-layouts.json".into(), &[layout], system_twelve);
            let mut json: serde_json::Value = serde_json::from_slice(&(saved.content)()).unwrap();
            let clock = json[0]["objects"].as_array_mut().unwrap().iter_mut().find(|o| o["role"] == CLOCK).unwrap();
            assert_eq!(clock["shows"], serde_json::json!({ "hours_24": hours_24, "seconds": seconds }));
            // A newer build trusts the link even when the old fields disagree with it.
            clock["shows"] = serde_json::json!({ "hours_24": !hours_24, "seconds": !seconds });
            let read = read_layouts(&json.to_string()).unwrap();
            assert_eq!(read[0].objects.iter().find(|o| item_of(o) == Some(CLOCK)).unwrap().link, Some(link));
        }
    }

    #[test]
    fn the_stage_tabs_picture_shows_the_time_a_timer_starts_from_and_never_its_name() {
        let mut layout = builtin_layouts().remove(2);
        let mut sermon = crate::timers::Timer::new("Sermon".to_owned());
        sermon.kind = crate::timers::Kind::Countdown { seconds: 30 * 60 };
        let now = std::time::Instant::now();
        sermon.start(now - std::time::Duration::from_secs(95));
        let mut walk_in = crate::timers::Timer::new("Walk in".to_owned());
        walk_in.kind = crate::timers::Kind::Elapsed { start: 90, end: None };
        layout.objects.push(crate::stage_editor::item_object(TIMER));
        // Words of the layout's own linked to a timer, as a box linked before keeps them.
        let mut linked = Object::text(Role("words".to_owned()), "[Timer: Walk in]");
        linked.link =
            Some(sp_model::TextLink::Timer { id: Some(walk_in.id), format: sp_model::TimerFormat::Automatic });
        let linked_id = linked.id;
        layout.objects.push(linked);
        let timers = vec![sermon, walk_in];
        let overlay = crate::output::Overlay { timers: timers.clone(), ..Default::default() };
        let live = slide(None, None, &overlay, &About::default(), &layout);
        let still = at_rest(&live, &timers);
        let item = still.objects.iter().find(|o| item_of(o) == Some(TIMER)).expect("the timer item");
        assert!(!item.hidden);
        assert_eq!(item.as_text(), Some("30:00"), "the time it starts from, not 28:25");
        let words = still.objects.iter().find(|o| o.id == linked_id).and_then(Object::as_text);
        assert_eq!(words, Some("01:30"), "in the box's own format");
        assert_eq!(still.objects.iter().filter(|o| shows_a_timer(o)).count(), 2);
        assert!(!still.objects.iter().any(|o| o.as_text().is_some_and(|t| t.contains("Sermon") || t.contains("Walk"))));
        // With no timer running the item has nothing to show, and stays hidden.
        let mut stopped = timers.clone();
        stopped.iter_mut().for_each(|timer| timer.reset(0));
        let overlay = crate::output::Overlay { timers: stopped.clone(), ..Default::default() };
        let still = at_rest(&slide(None, None, &overlay, &About::default(), &layout), &stopped);
        assert!(still.objects.iter().find(|o| item_of(o) == Some(TIMER)).is_some_and(|o| o.hidden));
    }

    #[test]
    fn the_words_on_the_stage_show_a_timers_time_never_its_name() {
        let layout = &builtin_layouts()[0];
        let mut sermon = crate::timers::Timer::new("Sermon".to_owned());
        sermon.kind = crate::timers::Kind::Countdown { seconds: 30 * 60 };
        sermon.start(std::time::Instant::now() - std::time::Duration::from_secs(95));
        // Boxes showing a timer, with the words a box linked before keeps.
        let timer_box = |id: Uuid| {
            let mut object = Object::text(Role::primary(), "[Timer: Sermon]");
            object.link = Some(sp_model::TextLink::Timer { id: Some(id), format: sp_model::TimerFormat::Automatic });
            object
        };
        // And a box showing the time, which shows it too, never `[Clock]`.
        let mut clock = Object::text(Role::primary(), "[Clock]");
        clock.link = Some(sp_model::TextLink::CLOCK);
        let now = Slide::new(vec![Object::text(Role::primary(), "One"), timer_box(sermon.id), clock]);
        let next =
            Slide::new(vec![Object::text(Role::primary(), "Two"), timer_box(sermon.id), timer_box(Uuid::new_v4())]);
        let overlay = crate::output::Overlay { timers: vec![sermon], ..Default::default() };
        let words = |shown: &Slide, item: &str| {
            let words: Vec<&str> = shown
                .objects
                .iter()
                .filter(|o| item_of(o) == Some(item) && !o.hidden)
                .filter_map(Object::as_text)
                .collect();
            words.join("|")
        };
        // On the stage screens: its time now (a timer deleted shows nothing).
        let live = slide(Some(&now), Some(&next), &overlay, &About::default(), layout);
        let lines = |words: String| words.lines().map(str::to_owned).collect::<Vec<_>>();
        let (now_words, next_words) = (lines(words(&live, NOW)), lines(words(&live, NEXT)));
        assert_eq!((now_words.len(), now_words[0].as_str()), (3, "One"), "{now_words:?}");
        assert!(counting_down_from(Some(&now_words[1]), 1705), "{now_words:?}");
        assert_eq!(now_words[2].matches(':').count(), 1, "the time of day: {now_words:?}");
        assert_eq!((next_words.len(), next_words[0].as_str()), (2, "Two"), "{next_words:?}");
        assert!(counting_down_from(Some(&next_words[1]), 1705), "{next_words:?}");
        // In the Stage tab's picture: the time it starts from.
        let pictured = still(Some(&now), Some(&next), &overlay, &About::default(), layout);
        assert_eq!(lines(words(&pictured, NOW))[..2], ["One", "30:00"]);
        assert_eq!(words(&pictured, NEXT), "Two\n30:00");
        for shown in [&live, &pictured] {
            assert!(
                !shown.objects.iter().any(|o| o.as_text().is_some_and(|t| t.contains("Sermon") || t.contains('[')))
            );
        }
    }

    #[test]
    fn the_stage_tabs_pictures_are_not_drawn_again_as_a_timer_runs() {
        let layout = &builtin_layouts()[0];
        // A time-of-day countdown's starting value depends on when the picture is drawn.
        let mut walk_in = crate::timers::Timer::new("Walk in".to_owned());
        walk_in.kind = crate::timers::Kind::CountdownTo { hour: 23, minute: 59, second: 59 };
        let mut sermon = crate::timers::Timer::new("Sermon".to_owned());
        sermon.start(std::time::Instant::now() - std::time::Duration::from_secs(40));
        let timer_box = |id: Uuid| {
            let mut object = Object::text(Role::primary(), "[Timer]");
            object.link = Some(sp_model::TextLink::Timer { id: Some(id), format: sp_model::TimerFormat::SecondsOnly });
            object
        };
        let mut own = layout.clone();
        let mut linked = timer_box(walk_in.id);
        linked.role = Some(Role("words".to_owned()));
        own.objects.push(linked);
        let words = Slide::new(vec![Object::text(Role::primary(), "One")]);
        let with_timers =
            Slide::new(vec![Object::text(Role::primary(), "One"), timer_box(walk_in.id), timer_box(sermon.id)]);
        let overlay = crate::output::Overlay { timers: vec![walk_in, sermon], ..Default::default() };
        let said = |now: &Slide| still_said(Some(now), Some(now), &overlay, &About::default(), &own);
        // What says the picture changed has no timer's time in it: the same as with no timer box
        // on the slide, whatever the timers show.
        assert_eq!(said(&with_timers), said(&words));
        assert!(!said(&with_timers).contains("Walk") && !said(&with_timers).contains("Sermon"));
        // The picture itself shows the time each starts from.
        let pictured = still(Some(&with_timers), None, &overlay, &About::default(), &own);
        let now_words: Vec<&str> =
            pictured.objects.iter().filter(|o| item_of(o) == Some(NOW)).filter_map(Object::as_text).collect();
        assert!(now_words[0].starts_with("One\n") && now_words[0].ends_with("\n300"), "{now_words:?}");
    }

    #[test]
    fn a_stopped_time_of_day_countdown_matches_its_card_in_the_stage_and_linked_text() {
        let mut layout = builtin_layouts().remove(2);
        let mut timer = crate::timers::Timer {
            kind: crate::timers::Kind::CountdownTo { hour: 23, minute: 0, second: 0 },
            ..crate::timers::Timer::new("Service".into())
        };
        let now = std::time::Instant::now();
        let day = 12 * 3600 + 59 * 60;
        timer.start(now);
        timer.stop(now, day);
        let format = sp_model::TimerFormat::HoursMinutesSeconds;
        let mut item = crate::stage_editor::item_object(TIMER);
        item.link = Some(TextLink::Timer { id: Some(timer.id), format });
        layout.objects.push(item);
        let mut text = Object::text(Role::primary(), "[Timer]");
        text.link = Some(sp_model::TextLink::Timer { id: Some(timer.id), format });
        let linked = Slide::new(vec![text]);
        let overlay = crate::output::Overlay { timers: vec![timer], ..Default::default() };

        let card_now = overlay.timers[0].text(now, day);
        let card_later = overlay.timers[0].text(now + std::time::Duration::from_secs(60), day + 60);
        assert_eq!(card_now, "10:01:00");
        assert_eq!(card_later, card_now);
        let stage = slide(None, None, &overlay, &About::default(), &layout);
        let shown = stage.objects.iter().find(|o| item_of(o) == Some(TIMER)).and_then(Object::as_text);
        assert_eq!(shown, Some(card_later.as_str()));
        let filled =
            crate::links::fill(&linked, &crate::links::Values { timers: &overlay.timers, ..Default::default() });
        assert_eq!(filled.objects[0].as_text(), Some(card_later.as_str()));
    }

    #[test]
    fn a_stage_timer_item_shows_its_time_in_the_format_it_is_set_to() {
        let mut layout = builtin_layouts().remove(2);
        let mut service = crate::timers::Timer::new("Service".to_owned());
        service.kind = crate::timers::Kind::Countdown { seconds: 3909 };
        layout.objects.push(crate::stage_editor::item_object(TIMER));
        let set = |layout: &mut ThemeTemplate, format| {
            layout.objects.last_mut().unwrap().link = Some(TextLink::Timer { id: Some(service.id), format });
        };
        set(&mut layout, sp_model::TimerFormat::Automatic);
        let overlay = crate::output::Overlay { timers: vec![service.clone()], ..Default::default() };
        let item = |layout: &ThemeTemplate, picture: bool| {
            let shown = slide(None, None, &overlay, &About::default(), layout);
            let shown = if picture { at_rest(&shown, &overlay.timers) } else { shown };
            shown.objects.iter().find(|o| item_of(o) == Some(TIMER)).and_then(|o| o.as_text().map(str::to_owned))
        };
        for (format, words, sample) in [
            (sp_model::TimerFormat::Automatic, "01:05:09", "24:10"),
            (sp_model::TimerFormat::HoursMinutesSeconds, "1:05:09", "0:24:10"),
            (sp_model::TimerFormat::MinutesSeconds, "65:09", "24:10"),
            (sp_model::TimerFormat::MinutesOnly, "65", "24"),
            (sp_model::TimerFormat::SecondsOnly, "3909", "1450"),
        ] {
            set(&mut layout, format);
            assert_eq!(item(&layout, false).as_deref(), Some(words), "on the stage, {format:?}");
            assert_eq!(item(&layout, true).as_deref(), Some(words), "in the Stage tab, {format:?}");
            // The editor's stand-in is in that format too.
            let edited = as_slide(&layout);
            let stand_in = edited.objects.iter().find(|o| item_of(o) == Some(TIMER)).and_then(Object::as_text);
            assert_eq!(stand_in, Some(sample), "{format:?}");
            // Saved and read again, it keeps its format, in its link and (for the dev.34 test
            // builds) in `shows`, where Automatic is written as nothing.
            let saved = layouts_to_save_at("stage-layouts.json".into(), std::slice::from_ref(&layout), true);
            let saved = String::from_utf8((saved.content)()).unwrap();
            assert_eq!(saved.contains("timer_format"), format != sp_model::TimerFormat::Automatic);
            let read = read_layouts(&saved).unwrap();
            assert_eq!(read[0], layout);
        }
        // Layouts saved before a timer item had a format read as Automatic.
        for layout in read_layouts(SAVED_BEFORE).expect("they read") {
            for object in layout.objects.iter().filter(|o| item_of(o) == Some(TIMER)) {
                assert!(matches!(object.link, Some(TextLink::Timer { format: sp_model::TimerFormat::Automatic, .. })));
            }
        }
        let older = r#"{"timer": "00000000-0000-0000-0000-000000000007", "seconds": true}"#;
        let shows: StageShows = serde_json::from_str(older).unwrap();
        assert_eq!((shows.timer_format, shows.seconds), (sp_model::TimerFormat::Automatic, Some(true)));
    }

    #[test]
    fn a_screen_picture_shows_an_audience_screen_and_falls_back_to_the_first() {
        let main = Screen::new("Main".to_owned(), Output::Automatic);
        let hdmi = Screen::new("HDMI main".to_owned(), Output::Window);
        let band = Screen::stage("Band".to_owned(), Output::Window);
        let screens = vec![band.clone(), main.clone(), hdmi.clone()];
        // The main one is the first audience screen, wherever it is in the list.
        assert_eq!(source_screen(None, &screens), (Some(main.id), false));
        assert_eq!(source_screen(Some(hdmi.id), &screens), (Some(hdmi.id), false));
        // A screen that has gone, or is now a stage screen, falls back to the main one, and says so.
        assert_eq!(source_screen(Some(sp_model::Uuid::new_v4()), &screens), (Some(main.id), true));
        assert_eq!(source_screen(Some(band.id), &screens), (Some(main.id), true));
        let mut changed = screens.clone();
        changed[2].kind = crate::screens::Kind::Stage;
        assert_eq!(source_screen(Some(hdmi.id), &changed), (Some(main.id), true));
        // Renamed, it is still the one shown: it is kept by its id.
        let mut renamed = screens.clone();
        renamed[2].name = "Projector".to_owned();
        assert_eq!(source_screen(Some(hdmi.id), &renamed), (Some(hdmi.id), false));
        // With no audience screen at all there is nothing to show.
        assert_eq!(source_screen(None, std::slice::from_ref(&band)), (None, false));
        // The screens' thread is told the screen each picture shows, never a stage screen.
        let mut layout = builtin_layouts().remove(0);
        for wanted in [None, Some(hdmi.id), Some(band.id), Some(sp_model::Uuid::new_v4())] {
            layout.objects.push(Object::screen(wanted));
        }
        let sent = with_sources(&layout, &screens);
        assert_eq!(sources(&sent), [main.id, hdmi.id]);
        assert!(!sources(&with_sources(&layout, &changed)).contains(&hdmi.id));
        assert_eq!(sources(&with_sources(&layout, std::slice::from_ref(&band))), [sp_model::Uuid::nil()]);
        // The layout keeps what was chosen: only the copy sent is told.
        assert!(matches!(layout.objects.last().unwrap().kind, ObjectKind::Screen { screen: Some(_), .. }));
        assert!(matches!(layout.objects[layout.objects.len() - 4].kind, ObjectKind::Screen { screen: None, .. }));
        // On the stage it is drawn where it is in the layout, in front of what comes before it.
        let shown = slide(None, None, &crate::output::Overlay::default(), &About::default(), &sent);
        assert!(matches!(shown.objects.last().unwrap().kind, ObjectKind::Screen { .. }));
        // The editor's Add menu offers only audience screens.
        let state = crate::home::HomeState { screens, ..Default::default() };
        let offered = crate::stage_editor::audience_screens(&state);
        assert_eq!(offered.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [main.id, hdmi.id]);
    }

    #[test]
    fn the_command_line_says_what_objects_show_and_moves_them() {
        let main = Screen::new("Main".to_owned(), Output::Automatic);
        let hdmi = Screen::new("HDMI main".to_owned(), Output::Window);
        let screens = vec![main.clone(), hdmi.clone()];
        let mut layout = builtin_layouts().remove(0);
        layout.objects.push(Object::screen(Some(hdmi.id)));
        layout.objects.push(Object::screen(None));
        let said: Vec<String> = objects(&layout).iter().map(|o| describe(o, &screens)).collect();
        assert_eq!(said[0], "shows clock");
        assert_eq!(said[said.len() - 2], "what HDMI main shows");
        assert_eq!(said[said.len() - 1], "what the main audience screen (Main) shows");
        let gone = describe(&layout.objects[layout.objects.len() - 2], std::slice::from_ref(&main));
        assert_eq!(gone, "what the main audience screen (Main) shows, as the screen it named has gone");
        // Moving the clock moves its box with it; moving a screen picture moves only it.
        let place = SlideRect { x: 10.0, y: 20.0, w: 300.0, h: 100.0 };
        let moved = with_frame(&layout, 0, place);
        assert_eq!(moved.objects[0].frame, Some(place));
        assert_eq!(moved.style_for(&Role(CLOCK.to_owned())).unwrap().rect, place);
        let last = moved.objects.len() - 1;
        let moved = with_frame(&moved, last, place);
        assert_eq!(moved.objects[last].frame, Some(place));
        assert_eq!(moved.boxes, with_frame(&layout, 0, place).boxes);
    }

    /// The first built-in layout (the words now and the next words, with the clock, a timer and
    /// the stage message), its words now and next words set to show these words of a song's
    /// slide and of a Bible passage's.
    fn words_set_to(songs: StageWords, bible: StageWords) -> ThemeTemplate {
        let mut layout = builtin_layouts().remove(0);
        for (chosen_songs, chosen_bible) in layout.objects.iter_mut().filter_map(words_choice) {
            (*chosen_songs, *chosen_bible) = (songs, bible);
        }
        layout
    }

    /// Which words a box showing a slide's words shows: the words now, the next words.
    fn chosen(object: &Object) -> Option<(StageWords, StageWords)> {
        words_choice(&mut object.clone()).map(|(songs, bible)| (*songs, *bible))
    }

    /// The words each object showing an item shows on a stage slide, in order, top first.
    fn words_of(stage: &Slide, item: &str) -> Vec<String> {
        stage
            .objects
            .iter()
            .filter(|o| !o.hidden && item_of(o) == Some(item))
            .filter_map(|o| o.as_text().map(str::to_owned))
            .collect()
    }

    /// A song in two languages, as one with a two-language theme has it.
    fn two_languages() -> sp_model::Presentation {
        sp_model::parse_song_text(
            "S",
            "We lift our voices\nWe lift our hands\n--\nNous levons nos voix\nNous levons nos mains\n\nOne song\n--\nUn seul chant\n",
        )
    }

    /// John 3:16-17 in two translations, as the Bible page makes it from the start: the first
    /// Bible's words in the main box with its reference, the second's in the translation box
    /// with its own.
    fn passage() -> sp_model::Presentation {
        let mut shelf = crate::bible::Shelf::shipped();
        let mut row = |id: &str, verse: Role, reference: Role| crate::bible::RowChoice {
            bible: shelf.get(shelf.position(id).expect("a shipped Bible")).expect("it reads"),
            verse: Some(verse),
            reference: Some(reference),
        };
        let rows = [
            row("syn", Role::primary(), Role::reference()),
            row("kjv", Role::translation(), Role::translation_reference()),
        ];
        let options = crate::bible::BibleOptions::default();
        crate::bible::build_passage(
            "John 3:16-17",
            &rows,
            &options,
            Some(BIBLE_TEMPLATE),
            &mut crate::passage_split::Asking::nothing(),
        )
        .expect("the passage")
    }

    /// Words on a slide as the words now showed them before they could be shown apart: every
    /// box's, on its own lines, in the slide's order.
    fn joined(slide: &Slide) -> String {
        let texts = slide.texts();
        let words: Vec<&str> = texts.iter().map(|(_, text)| text.as_str()).filter(|t| !t.trim().is_empty()).collect();
        words.join("\n")
    }

    #[test]
    fn her_stage_shows_a_songs_main_words_and_every_translation_of_a_passage() {
        // GitHub #3: the stage shows both Bible translations but only the song's main language.
        let layout = words_set_to(StageWords::Main, StageWords::All);
        let song = two_languages();
        let (now, next) = (song.slide(0).unwrap().1, song.slide(1).unwrap().1);
        let stage = slide(Some(now), Some(next), &overlay(), &about(), &layout);
        assert_eq!(words_of(&stage, NOW), ["We lift our voices\nWe lift our hands"]);
        assert_eq!(words_of(&stage, NEXT), ["One song"]);
        assert!(stage.texts().iter().all(|(_, words)| !words.contains("Nous") && !words.contains("Un seul")));
        // The same items, a passage on screen: both translations, each a block with its reference,
        // the main one first.
        let passage = passage();
        let (verse, then) = (passage.slide(0).unwrap().1, passage.slide(1).unwrap().1);
        assert_eq!(verse.template, Some(BIBLE_TEMPLATE));
        let stage = slide(Some(verse), Some(then), &overlay(), &about(), &layout);
        let with_reference = |slide: &Slide, words: Role, reference: Role| {
            format!("{}\n{}", slide.text_for(&words).unwrap(), slide.text_for(&reference).unwrap())
        };
        let both = |slide: &Slide| {
            vec![
                with_reference(slide, Role::primary(), Role::reference()),
                with_reference(slide, Role::translation(), Role::translation_reference()),
            ]
        };
        let shown = words_of(&stage, NOW);
        assert_eq!(shown, both(verse));
        assert!(shown[0].starts_with("Ибо так возлюбил Бог мир") && shown[1].starts_with("For God so loved"));
        assert_eq!(words_of(&stage, NEXT), both(then));
    }

    #[test]
    fn the_words_now_and_next_show_the_words_chosen_for_songs_and_for_the_bible_apart() {
        let song = two_languages();
        let line = song.slide(0).unwrap().1;
        let passage = passage();
        let verse = passage.slide(0).unwrap().1;
        let now =
            |layout: &ThemeTemplate, on: &Slide| words_of(&slide(Some(on), None, &overlay(), &about(), layout), NOW);
        let (main, translation) =
            (line.text_for(&Role::primary()).unwrap(), line.text_for(&Role::translation()).unwrap());
        // Every language: the main words above the translation, as two blocks.
        let every = words_set_to(StageWords::All, StageWords::All);
        assert_eq!(now(&every, line), [main, translation]);
        assert_eq!(now(&every, verse).len(), 2);
        // The translation alone; the main translation of a passage alone, with its reference.
        let other_way = words_set_to(StageWords::Translation, StageWords::Main);
        assert_eq!(now(&other_way, line), [translation]);
        let first =
            format!("{}\n{}", verse.text_for(&Role::primary()).unwrap(), verse.text_for(&Role::reference()).unwrap());
        assert_eq!(now(&other_way, verse), std::slice::from_ref(&first));
        // A song's choice never touches a passage, nor the Bible's a song.
        assert_eq!(now(&words_set_to(StageWords::Main, StageWords::All), verse).len(), 2);
        assert_eq!(now(&words_set_to(StageWords::All, StageWords::Main), line), [main, translation]);
        // A third Bible in a box of the theme's own is a translation too: left out with the main
        // translation alone, a block after the others with every one.
        let mut three = verse.clone();
        three.objects.push(Object::text(Role("spanish-verse".to_owned()), "Porque de tal manera"));
        assert_eq!(now(&other_way, &three), [first]);
        assert_eq!(now(&every, &three).last().map(String::as_str), Some("Porque de tal manera"));
        // Words with no role (a text box added to a slide) go with the main words, as the main
        // box takes them.
        let mut added = line.clone();
        added.objects.push(Object { role: None, ..Object::text(Role::primary(), "Key of G") });
        let main_only = words_set_to(StageWords::Main, StageWords::All);
        assert_eq!(now(&main_only, &added), [format!("{main}\nKey of G")]);
        // The translation alone of a song in one language: the item shows no words, its box stays.
        let one = sp_model::parse_song_text("S", "Only English\n");
        let stage = slide(Some(one.slide(0).unwrap().1), None, &overlay(), &about(), &other_way);
        let item = stage.objects.iter().find(|o| item_of(o) == Some(NOW)).unwrap();
        assert_eq!((item.hidden, item.as_text()), (false, Some("")));
    }

    #[test]
    fn by_default_the_words_are_those_shown_before_and_one_language_is_drawn_as_it_was() {
        let layout = builtin_layouts().remove(0);
        let item = object(&layout, NOW).clone();
        let one = sp_model::parse_song_text("S", "Only English\nTwo lines\n");
        let mut one_translation = passage().slide(0).unwrap().1.clone();
        one_translation
            .objects
            .retain(|o| o.role != Some(Role::translation()) && o.role != Some(Role::translation_reference()));
        for on in [one.slide(0).unwrap().1, &one_translation] {
            // One object, the item's own, in its place, with the words it always had.
            let stage = slide(Some(on), None, &overlay(), &about(), &layout);
            let shown: Vec<&Object> = stage.objects.iter().filter(|o| item_of(o) == Some(NOW)).collect();
            assert_eq!(shown.len(), 1);
            let mut was = item.clone();
            was.set_text(&joined(on));
            assert_eq!(shown[0], &was);
        }
        // In two languages, the same words in the same order, only apart.
        for on in [two_languages().slide(0).unwrap().1.clone(), passage().slide(0).unwrap().1.clone()] {
            let stage = slide(Some(&on), None, &overlay(), &about(), &layout);
            let blocks = words_of(&stage, NOW);
            assert_eq!(blocks.len(), 2);
            let mut lines: Vec<&str> = blocks.iter().flat_map(|block| block.lines()).collect();
            let mut before: Vec<String> = joined(&on).lines().map(str::to_owned).collect();
            lines.sort_unstable();
            before.sort_unstable();
            assert_eq!(lines, before);
        }
    }

    #[test]
    fn two_languages_are_drawn_as_blocks_one_under_the_other_in_the_items_place() {
        let layout = builtin_layouts().remove(0);
        let item = object(&layout, NOW).clone();
        let frame = item.frame.unwrap();
        let song = sp_model::parse_song_text("S", "One\nTwo\nThree\n--\nUn\n");
        let now = song.slide(0).unwrap().1;
        let stage = slide(Some(now), None, &overlay(), &about(), &layout);
        let blocks: Vec<&Object> = stage.objects.iter().filter(|o| item_of(o) == Some(NOW)).collect();
        assert_eq!(blocks.len(), 2);
        let (top, bottom) = (blocks[0].frame.unwrap(), blocks[1].frame.unwrap());
        // The first keeps the item's id, so the layout's own copy of it isn't drawn behind; the
        // other's is made from it, the same each time.
        assert_eq!(blocks[0].id, item.id);
        assert_ne!(blocks[1].id, item.id);
        let again = slide(Some(now), None, &overlay(), &about(), &layout);
        assert!(again.objects.iter().filter(|o| item_of(o) == Some(NOW)).eq(blocks.iter().copied()));
        // In the item's place, one above the other with a gap, each as tall as its share of the
        // lines: three lines over one.
        assert_eq!((top.x, top.w, bottom.x, bottom.w), (frame.x, frame.w, frame.x, frame.w));
        assert_eq!(top.y, frame.y);
        assert!(bottom.y > top.y + top.h, "a gap between them");
        assert!((bottom.y + bottom.h - (frame.y + frame.h)).abs() < 0.01);
        assert!((top.h - 3.0 * bottom.h).abs() < 0.01, "{top:?} {bottom:?}");
        // The item is set in the middle: its blocks keep together about the gap.
        let valign = |o: &Object| o.text_style().and_then(|s| s.valign);
        assert_eq!((valign(blocks[0]), valign(blocks[1])), (Some(VAlign::Bottom), Some(VAlign::Top)));
        // The rest of the item's look is its own: size, colour, fill.
        for block in &blocks {
            let mut look = block.text_style().unwrap().clone();
            look.valign = item.text_style().unwrap().valign;
            assert_eq!(&look, item.text_style().unwrap());
            assert_eq!(block.fill, item.fill);
        }
        // The next words, set at the top, keep their blocks at the top of theirs.
        let next = slide(None, Some(now), &overlay(), &about(), &layout);
        let next_blocks: Vec<&Object> = next.objects.iter().filter(|o| item_of(o) == Some(NEXT)).collect();
        assert_eq!(next_blocks.len(), 2);
        assert!(next_blocks.iter().all(|o| valign(o) == object(&layout, NEXT).text_style().unwrap().valign));
        // Turned a quarter, the blocks turn about the item's middle together: the first is now at
        // its right.
        let mut turned = layout.clone();
        turned.objects.iter_mut().find(|o| item_of(o) == Some(NOW)).unwrap().rotation = 90.0;
        let stage = slide(Some(now), None, &overlay(), &about(), &turned);
        let blocks: Vec<SlideRect> =
            stage.objects.iter().filter(|o| item_of(o) == Some(NOW)).map(|o| o.frame.unwrap()).collect();
        let middle = |r: &SlideRect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let centre = middle(&frame);
        let (first, second) = (middle(&blocks[0]), middle(&blocks[1]));
        assert!(first.0 > centre.0 && second.0 < centre.0, "{first:?} {second:?} about {centre:?}");
        assert!((first.1 - centre.1).abs() < 0.01 && (second.1 - centre.1).abs() < 0.01);
    }

    #[test]
    fn layouts_saved_before_the_choice_read_as_every_language_and_the_choice_is_saved() {
        // A layout as dev.32 saved it: an item object with settings of its own, and none of these.
        let saved = r#"[{"id":"7374616765000000000000000000000a","name":"Band","boxes":[],
            "objects":[{"id":"00000000-0000-0000-0000-000000000001","name":"Current Slide","role":"now",
            "frame":{"x":60.0,"y":130.0,"w":1800.0,"h":560.0},"shows":{"lines":2},"kind":"text","text":""}]}]"#;
        let read = read_layouts(saved).expect("it reads");
        let item = &read[0].objects[0];
        assert_eq!((item.shows.songs, item.shows.bible, item.shows.lines), (StageWords::All, StageWords::All, 2));
        // Set, the choice is saved and read back; left at every language, nothing is written.
        let set = words_set_to(StageWords::Main, StageWords::All);
        let text = serde_json::to_string(&set).unwrap();
        assert!(text.contains(r#""songs":"main""#) && !text.contains(r#""bible":"#), "{text}");
        assert_eq!(serde_json::from_str::<ThemeTemplate>(&text).unwrap(), set);
        assert!(!serde_json::to_string(&builtin_layouts()).unwrap().contains("\"shows\""));
    }

    #[test]
    fn the_words_chosen_in_the_editor_stay_with_the_layout() {
        let layout = builtin_layouts().remove(0);
        let (mut draft, _) = draft_of(&layout);
        // Chosen in the inspector, on the editor's copy of the item.
        let item = draft.slide.objects.iter_mut().find(|o| item_of(o) == Some(NOW)).unwrap();
        (item.shows.songs, item.shows.bible) = (StageWords::Main, StageWords::Main);
        let kept = with_slide(&layout, &draft.slide);
        assert_eq!(chosen(object(&kept, NOW)), Some((StageWords::Main, StageWords::Main)));
        assert_eq!(chosen(object(&kept, NEXT)), Some((StageWords::All, StageWords::All)), "the next words keep theirs");
        // Opened again, the editor has it; saved and read again, so does the layout.
        let again = as_slide(&kept);
        assert!(
            again
                .objects
                .iter()
                .any(|o| { item_of(o) == Some(NOW) && chosen(o) == Some((StageWords::Main, StageWords::Main)) })
        );
        let read: Vec<ThemeTemplate> =
            read_layouts(&serde_json::to_string(std::slice::from_ref(&kept)).unwrap()).unwrap();
        assert_eq!(read[0], kept);
        // And the stage shows the main words alone.
        let song = two_languages();
        let stage = slide(Some(song.slide(0).unwrap().1), None, &overlay(), &about(), &kept);
        assert_eq!(words_of(&stage, NOW), [song.slide(0).unwrap().1.text_for(&Role::primary()).unwrap()]);
    }
}

/// Stage layouts as dev.33 and the dev.34 test builds wrote them: what each item shows, and what
/// a saved layout tells dev.33.
#[cfg(test)]
mod saved_layout_tests {
    use super::tests::counting_down_from;
    use super::*;

    /// Stage layouts as dev.33 wrote them (each item's settings in `shows`, words of the layout's
    /// own linked to the notes, the next slide, a timer and the song's title), and as a dev.34
    /// test build did (the clock's form in its link, a timer item's format in `shows`).
    const SAVED_DEV33: &str = include_str!("testdata/stage-layouts-dev33.json");

    /// How dev.33 reads an item's settings: what a layout saved now must still tell it.
    #[derive(Debug, Default, PartialEq, serde::Deserialize)]
    struct Dev33Shows {
        #[serde(default)]
        timer: Option<Uuid>,
        #[serde(default)]
        hours_24: bool,
        #[serde(default)]
        seconds: bool,
        #[serde(default)]
        lines: u8,
        #[serde(default)]
        songs: StageWords,
        #[serde(default)]
        bible: StageWords,
    }

    /// How dev.33 reads a link: a layout or a slide saved now must still read there.
    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(tag = "to", rename_all = "snake_case")]
    enum Dev33Link {
        Clock,
        Date,
        Timer {
            id: Uuid,
            #[serde(default)]
            format: sp_model::TimerFormat,
        },
        SongTitle,
        Group,
        SlideLabel,
        NextSlide,
        Notes,
        StageMessage,
        Copyright,
    }

    /// What the stage draws in a layout: each object by the end of its id, hidden or not, its
    /// words (a running timer's as RUNNING), its place and its fill.
    fn drawn(layout: &ThemeTemplate, with_slides: bool) -> String {
        let song = sp_model::parse_song_text("S", "[Chorus]\nOne\n--\nОдин\n\nTwo\n--\nДва\n");
        let mut now = song.slide(0).unwrap().1.clone();
        now.notes = Some("First\nSecond\nThird".to_owned());
        let next = song.slide(1).unwrap().1.clone();
        let mut sermon = crate::timers::Timer::new("Sermon".to_owned());
        sermon.id = Uuid::from_u128(0xa001);
        sermon.kind = crate::timers::Kind::Countdown { seconds: 30 * 60 };
        let mut walk_in = crate::timers::Timer::new("Walk in".to_owned());
        walk_in.id = Uuid::from_u128(0xa002);
        walk_in.kind = crate::timers::Kind::Countdown { seconds: 5 * 60 };
        walk_in.start(std::time::Instant::now());
        let overlay = crate::output::Overlay {
            timers: vec![sermon, walk_in],
            stage_message: Some("Wrap up".to_owned()),
            ..Default::default()
        };
        let about = About { title: Some("Song".to_owned()), group: Some("Chorus".to_owned()) };
        let clock = crate::clock::Reading { time: jiff::civil::time(15, 4, 5, 0), twelve: true };
        let (now, next) = if with_slides { (Some(&now), Some(&next)) } else { (None, None) };
        let shown = slide_at(now, next, &overlay, &about, layout, clock);
        let lines: Vec<String> = shown
            .objects
            .iter()
            .map(|object| {
                let words = match object.as_text() {
                    Some(text) if counting_down_from(Some(text), 300) => "RUNNING".to_owned(),
                    other => format!("{other:?}"),
                };
                let id = object.id.simple().to_string();
                format!("{} hidden={} {words} {:?} {:?}", &id[id.len() - 4..], object.hidden, object.frame, object.fill)
            })
            .collect();
        lines.join("\n")
    }

    /// The words each item stands in with in the editor.
    fn stand_ins(layout: &ThemeTemplate) -> String {
        let words: Vec<String> = as_slide(layout).objects.iter().map(|o| format!("{:?}", o.as_text())).collect();
        words.join(" | ")
    }

    /// What those layouts drew before items had links, by the code of that time (the dev.34
    /// release candidate): a timer item's first one running and one by name, the notes' lines,
    /// the words now and next in the languages chosen, and the layout's own linked words.
    const DRAWN_BY_RC: &str = r#"Band (dev.33) true:
c001 hidden=false Some("15:04") Some(SlideRect { x: 1360.0, y: 24.0, w: 520.0, h: 90.0 }) None
c002 hidden=false RUNNING Some(SlideRect { x: 60.0, y: 24.0, w: 600.0, h: 90.0 }) None
c003 hidden=false Some("30:00") Some(SlideRect { x: 700.0, y: 24.0, w: 600.0, h: 90.0 }) None
c004 hidden=true Some("") Some(SlideRect { x: 700.0, y: 120.0, w: 600.0, h: 90.0 }) None
c005 hidden=false Some("One") Some(SlideRect { x: 60.0, y: 220.0, w: 1800.0, h: 180.0 }) None
7ea8 hidden=false Some("Один") Some(SlideRect { x: 60.0, y: 440.0, w: 1800.0, h: 180.0 }) None
c006 hidden=false Some("One") Some(SlideRect { x: 60.0, y: 640.0, w: 900.0, h: 120.0 }) None
c007 hidden=false Some("NEXT") Some(SlideRect { x: 60.0, y: 770.0, w: 600.0, h: 50.0 }) None
c008 hidden=false Some("Два") Some(SlideRect { x: 60.0, y: 830.0, w: 900.0, h: 200.0 }) None
c009 hidden=false Some("Two") Some(SlideRect { x: 960.0, y: 830.0, w: 900.0, h: 90.0 }) None
7ea4 hidden=false Some("Два") Some(SlideRect { x: 960.0, y: 940.0, w: 900.0, h: 90.0 }) None
c00a hidden=false Some("First\nSecond") Some(SlideRect { x: 960.0, y: 640.0, w: 900.0, h: 180.0 }) None
c00b hidden=false Some("Song") Some(SlideRect { x: 1300.0, y: 120.0, w: 600.0, h: 90.0 }) None
c00c hidden=false Some("Chorus") Some(SlideRect { x: 60.0, y: 120.0, w: 600.0, h: 90.0 }) None
c00d hidden=false Some("Wrap up") Some(SlideRect { x: 0.0, y: 980.0, w: 1920.0, h: 100.0 }) Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
c00e hidden=false Some("First\nSecond\nThird") Some(SlideRect { x: 0.0, y: 0.0, w: 400.0, h: 100.0 }) None
c00f hidden=false Some("Two\nДва") Some(SlideRect { x: 400.0, y: 0.0, w: 400.0, h: 100.0 }) None
c010 hidden=false Some("30:00") Some(SlideRect { x: 800.0, y: 0.0, w: 400.0, h: 100.0 }) None
c011 hidden=false Some("Song") Some(SlideRect { x: 1200.0, y: 0.0, w: 400.0, h: 100.0 }) None
Band (dev.33) false:
c001 hidden=false Some("15:04") Some(SlideRect { x: 1360.0, y: 24.0, w: 520.0, h: 90.0 }) None
c002 hidden=false RUNNING Some(SlideRect { x: 60.0, y: 24.0, w: 600.0, h: 90.0 }) None
c003 hidden=false Some("30:00") Some(SlideRect { x: 700.0, y: 24.0, w: 600.0, h: 90.0 }) None
c004 hidden=true Some("") Some(SlideRect { x: 700.0, y: 120.0, w: 600.0, h: 90.0 }) None
c005 hidden=true Some("") Some(SlideRect { x: 60.0, y: 220.0, w: 1800.0, h: 400.0 }) None
c006 hidden=true Some("") Some(SlideRect { x: 60.0, y: 640.0, w: 900.0, h: 120.0 }) None
c007 hidden=true Some("") Some(SlideRect { x: 60.0, y: 770.0, w: 600.0, h: 50.0 }) None
c008 hidden=true Some("") Some(SlideRect { x: 60.0, y: 830.0, w: 900.0, h: 200.0 }) None
c009 hidden=true Some("") Some(SlideRect { x: 960.0, y: 830.0, w: 900.0, h: 200.0 }) None
c00a hidden=true Some("") Some(SlideRect { x: 960.0, y: 640.0, w: 900.0, h: 180.0 }) None
c00b hidden=false Some("Song") Some(SlideRect { x: 1300.0, y: 120.0, w: 600.0, h: 90.0 }) None
c00c hidden=false Some("Chorus") Some(SlideRect { x: 60.0, y: 120.0, w: 600.0, h: 90.0 }) None
c00d hidden=false Some("Wrap up") Some(SlideRect { x: 0.0, y: 980.0, w: 1920.0, h: 100.0 }) Some(Rgba { r: 190, g: 30, b: 30, a: 255 })
c00e hidden=false Some("") Some(SlideRect { x: 0.0, y: 0.0, w: 400.0, h: 100.0 }) None
c00f hidden=false Some("") Some(SlideRect { x: 400.0, y: 0.0, w: 400.0, h: 100.0 }) None
c010 hidden=false Some("30:00") Some(SlideRect { x: 800.0, y: 0.0, w: 400.0, h: 100.0 }) None
c011 hidden=false Some("Song") Some(SlideRect { x: 1200.0, y: 0.0, w: 400.0, h: 100.0 }) None
Band (dev.33) stand-ins: Some("22:42") | Some("24:10") | Some("24:10") | Some("24:10") | Some("The words on screen now") | Some("The words on screen now") | Some("NEXT") | Some("The next slide's words") | Some("The next slide's words") | Some("Line 1 of the notes\nLine 2 of the notes") | Some("Song Title") | Some("Chorus") | Some("A note for the stage") | Some("[Slide Notes]") | Some("[Next Slide]") | Some("[Timer: Sermon]") | Some("[Song Title]")
Band (dev.34 test build) true:
d001 hidden=false Some("15:04:05") Some(SlideRect { x: 1360.0, y: 24.0, w: 520.0, h: 90.0 }) None
d002 hidden=false RUNNING Some(SlideRect { x: 60.0, y: 24.0, w: 600.0, h: 90.0 }) None
d003 hidden=false Some("30") Some(SlideRect { x: 700.0, y: 24.0, w: 600.0, h: 90.0 }) None
d004 hidden=false Some("0:30:00") Some(SlideRect { x: 800.0, y: 0.0, w: 400.0, h: 100.0 }) None
Band (dev.34 test build) false:
d001 hidden=false Some("15:04:05") Some(SlideRect { x: 1360.0, y: 24.0, w: 520.0, h: 90.0 }) None
d002 hidden=false RUNNING Some(SlideRect { x: 60.0, y: 24.0, w: 600.0, h: 90.0 }) None
d003 hidden=false Some("30") Some(SlideRect { x: 700.0, y: 24.0, w: 600.0, h: 90.0 }) None
d004 hidden=false Some("0:30:00") Some(SlideRect { x: 800.0, y: 0.0, w: 400.0, h: 100.0 }) None
Band (dev.34 test build) stand-ins: Some("22:42:15") | Some("1450") | Some("24") | Some("[Timer]")"#;

    /// Everything a layout tells dev.33 of its items: each object's settings as dev.33 reads them.
    fn dev33_shows(saved: &str) -> Vec<(String, Dev33Shows)> {
        let layouts: serde_json::Value = serde_json::from_str(saved).unwrap();
        let mut shows = Vec::new();
        for object in layouts.as_array().unwrap().iter().flat_map(|layout| layout["objects"].as_array().unwrap()) {
            let id = object["id"].as_str().unwrap().to_owned();
            let read = object.get("shows").map(|shows| serde_json::from_value(shows.clone()).unwrap());
            shows.push((id, read.unwrap_or_default()));
            // Its link, if it has one, reads there too.
            if let Some(link) = object.get("link") {
                serde_json::from_value::<Dev33Link>(link.clone()).unwrap_or_else(|e| panic!("{link}: {e}"));
            }
        }
        shows
    }

    #[test]
    fn stage_layouts_saved_by_dev33_and_the_test_builds_draw_as_they_did() {
        let layouts = read_layouts(SAVED_DEV33).expect("they read");
        let picture = |layouts: &[ThemeTemplate]| {
            let mut lines = Vec::new();
            for layout in layouts {
                for with_slides in [true, false] {
                    lines.push(format!("{} {with_slides}:\n{}", layout.name, drawn(layout, with_slides)));
                }
                lines.push(format!("{} stand-ins: {}", layout.name, stand_ins(layout)));
            }
            lines.join("\n")
        };
        assert_eq!(picture(&layouts), DRAWN_BY_RC);
        // Saved and read again, they draw the same.
        let saved = layouts_to_save_at("stage-layouts.json".into(), &layouts, true);
        let saved = String::from_utf8((saved.content)()).unwrap();
        let read = read_layouts(&saved).unwrap();
        assert_eq!(read, layouts);
        assert_eq!(picture(&read), DRAWN_BY_RC);
        // And dev.33 reads every item's settings as it wrote them, every link too.
        let dev33 = &dev33_shows(&saved)[..17];
        assert_eq!(dev33, &dev33_shows(SAVED_DEV33)[..17]);
        // The test build's clock, by its link: 24 hours, with seconds.
        let clock = &dev33_shows(&saved)[17].1;
        assert_eq!((clock.hours_24, clock.seconds), (true, true));
        let timer = &dev33_shows(&saved)[19].1;
        assert_eq!(timer.timer, Some(Uuid::from_u128(0xa001)));
        // Saved again by dev.33, which writes each link without its settings and `shows` without
        // a timer's format, they still draw the same: the notes' lines and the next words' choice
        // from `shows`, a timer's format from its link.
        let mut file: serde_json::Value = serde_json::from_str(&saved).unwrap();
        let objects = |file: &mut serde_json::Value| -> Vec<serde_json::Value> {
            file.as_array_mut()
                .unwrap()
                .iter_mut()
                .flat_map(|layout| layout["objects"].as_array().unwrap().clone())
                .collect()
        };
        for layout in file.as_array_mut().unwrap() {
            for object in layout["objects"].as_array_mut().unwrap() {
                if let Some(link) = object.get_mut("link").and_then(|link| link.as_object_mut()) {
                    for setting in ["lines", "songs", "bible"] {
                        link.remove(setting);
                    }
                    if link["to"] == "clock" {
                        link.remove("format");
                    }
                }
                if let Some(shows) = object.get_mut("shows").and_then(|shows| shows.as_object_mut()) {
                    shows.remove("timer_format");
                }
            }
        }
        assert!(objects(&mut file).iter().any(|o| o["shows"]["lines"] == 2 && o["link"]["to"] == "notes"));
        let resaved = serde_json::to_string(&file).unwrap();
        assert_eq!(picture(&read_layouts(&resaved).unwrap()), DRAWN_BY_RC);
        // A timer chosen in dev.33 for the item that showed the first one running is the one shown.
        let first = Uuid::from_u128(0xc002);
        let objects = file[0]["objects"].as_array_mut().unwrap();
        let first_running = objects.iter_mut().find(|o| o["id"] == first.to_string()).unwrap();
        assert!(first_running["link"]["id"] == Uuid::nil().to_string(), "{first_running}");
        first_running["shows"] = serde_json::json!({ "timer": Uuid::from_u128(0xa001) });
        let read = read_layouts(&serde_json::to_string(&file).unwrap()).unwrap();
        let item = read[0].objects.iter().find(|o| o.id == first).unwrap();
        assert_eq!(
            item.link,
            Some(TextLink::Timer { id: Some(Uuid::from_u128(0xa001)), format: sp_model::TimerFormat::Automatic })
        );
    }
}
