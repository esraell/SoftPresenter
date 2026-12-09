//! Filling in linked text: each text box linked to something (the time, a timer, the song's
//! title…) shows its value now in place of its words, on the screens and in the preview.

use std::borrow::Cow;
use std::time::Instant;

use sp_model::{Slide, TextLink, Theme, ThemeTemplate, TimerFormat, Uuid};

use crate::timers::{self, Timer};

/// What linked text can show, as it is now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Values<'a> {
    pub timers: &'a [Timer],
    pub clock: crate::clock::Reading,
    pub title: Option<&'a str>,
    pub group: Option<&'a str>,
    pub next: Option<&'a Slide>,
    pub stage_message: Option<&'a str>,
    pub copyright: Option<&'a str>,
}

/// What a linked timer shows, if it exists.
pub fn timer_value(id: sp_model::Uuid, format: TimerFormat, timers: &[Timer]) -> Option<String> {
    let timer = timers.iter().find(|timer| timer.id == id)?;
    Some(timers::format_timer(timer.value(Instant::now(), timers::seconds_into_day()), format))
}

/// What a link shows now, on a slide.
pub fn value(link: TextLink, slide: &Slide, values: &Values) -> String {
    let owned = |text: Option<&str>| text.unwrap_or("").to_owned();
    match link {
        TextLink::Clock { format } => values.clock.text(format),
        TextLink::Date => chrono::Local::now().format("%A, %-d %B %Y").to_string(),
        TextLink::Timer { id, format } => timer_value(id, format, values.timers).unwrap_or_default(),
        TextLink::SongTitle => owned(values.title),
        TextLink::Group => owned(values.group),
        TextLink::SlideLabel => owned(slide.label.as_deref()),
        // A box showing a timer on the next slide says its time, as it will there.
        TextLink::NextSlide => values.next.map_or_else(String::new, |next| {
            timers_now(next, values.timers)
                .texts()
                .into_iter()
                .map(|(_, text)| text)
                .filter(|text| !text.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        }),
        TextLink::Notes => owned(slide.notes.as_deref()),
        TextLink::StageMessage => owned(values.stage_message),
        TextLink::Copyright => owned(values.copyright),
    }
}

/// The slide with each linked text box showing its value now. A slide with no links is
/// handed back as it is.
pub fn fill<'s>(slide: &'s Slide, values: &Values) -> Cow<'s, Slide> {
    if !slide.objects.iter().any(|object| object.link.is_some()) {
        return Cow::Borrowed(slide);
    }
    let mut filled = slide.clone();
    for object in &mut filled.objects {
        if let Some(link) = object.link {
            object.set_text(&value(link, slide, values));
        }
    }
    Cow::Owned(filled)
}

/// Fill a theme layout's clocks while leaving them in the layout's drawing order.
pub fn fill_layout_clocks(slide: &mut Slide, theme: &Theme, clock: crate::clock::Reading) {
    if !theme.all_templates().any(layout_has_clocks) {
        slide.layout_clock_text.clear();
        return;
    }
    slide.layout_clock_text = theme
        .template_for(slide)
        .into_iter()
        .flat_map(|template| &template.objects)
        .filter_map(|object| match object.link {
            Some(TextLink::Clock { format }) if !object.hidden => Some((object.id, clock.text(format))),
            _ => None,
        })
        .collect();
}

fn layout_has_clocks(template: &ThemeTemplate) -> bool {
    template.objects.iter().any(|object| !object.hidden && object.is_clock())
}

pub fn layout_clocks_tick(slide: &Slide, theme: &Theme, version: Option<Uuid>) -> bool {
    theme.all_templates().any(layout_has_clocks)
        && version
            .and_then(|version| theme.version_template_for(slide, version))
            .or_else(|| theme.template_for(slide))
            .is_some_and(layout_has_clocks)
}

/// The slide with each box linked to a timer showing its time now, in the box's format, as the
/// screens show it (nothing for a timer that no longer exists), in place of the words it keeps
/// (`[Timer: name]` in an older box): for a slide's words drawn in another box (the stage's
/// words on screen now and next, a box showing the next slide). Other links keep their words.
pub fn timers_now<'s>(slide: &'s Slide, timers: &[Timer]) -> Cow<'s, Slide> {
    if !shows_a_timer(slide) {
        return Cow::Borrowed(slide);
    }
    let mut filled = slide.clone();
    for object in &mut filled.objects {
        if let Some(TextLink::Timer { id, format }) = object.link {
            object.set_text(&timer_value(id, format, timers).unwrap_or_default());
        }
    }
    Cow::Owned(filled)
}

/// True when a slide has linked text that changes as time passes: the time, a timer, or the
/// next slide (`next`) where a box on it shows a timer.
pub fn ticks(slide: &Slide, next: Option<&Slide>) -> bool {
    slide.objects.iter().any(|object| match object.link {
        Some(TextLink::NextSlide) => next.is_some_and(shows_a_timer),
        Some(link) => link.ticks(),
        None => false,
    })
}

/// The words stored in a linked box before it is filled in: `[Clock]`, `[Timer]`. A box linked
/// to a timer draws a time and never the timer's name, so its words don't name it either (a box
/// linked before may keep `[Timer: name]`, which nothing draws: see [`at_rest`]).
pub fn placeholder(link: TextLink) -> String {
    format!("[{}]", link.name())
}

/// What a box linked to a timer shows where nothing is live (a slide's picture, the slides'
/// words, the phone page's pictures): the time the timer starts from
/// ([`Timer::start_value`]), in the box's format; `[Timer]` when the timer no longer exists.
pub fn timer_at_rest(id: sp_model::Uuid, format: TimerFormat, timers: &[Timer]) -> String {
    timers.iter().find(|timer| timer.id == id).map_or_else(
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
    fn old_slide_clocks_keep_their_display_and_round_trip() {
        let old = r#"{
            "id": "00000000-0000-0000-0000-000000000001",
            "name": "Clock",
            "kind": "text",
            "text": "[Clock]",
            "link": { "to": "clock" }
        }"#;
        let object: Object = serde_json::from_str(old).unwrap();
        let Some(TextLink::Clock { format }) = object.link else { panic!("clock link") };
        assert_eq!(format.unwrap_or_default(), sp_model::ClockFormat::AUTOMATIC);
        let slide = Slide::new(vec![object]);
        let time = chrono::NaiveTime::from_hms_opt(15, 4, 5).unwrap();
        let values = Values { clock: crate::clock::Reading { time, twelve: false }, ..Default::default() };
        assert_eq!(fill(&slide, &values).objects[0].as_text(), Some("3:04"));
        let read: Slide = serde_json::from_str(&serde_json::to_string(&slide).unwrap()).unwrap();
        assert_eq!(read, slide);
        assert_eq!(fill(&read, &values).objects[0].as_text(), Some("3:04"));
    }

    #[test]
    fn linked_boxes_show_their_values_and_others_keep_their_words() {
        let mut timer = Timer::new("Sermon".to_owned());
        timer.start(Instant::now());
        let mut clock = Object::text(Role::primary(), "[Clock]");
        clock.link = Some(TextLink::CLOCK);
        let mut countdown = Object::text(Role::translation(), "[Timer]");
        countdown.link = Some(TextLink::Timer { id: timer.id, format: TimerFormat::Automatic });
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
            placeholder(TextLink::Timer { id: sp_model::Uuid::nil(), format: TimerFormat::Automatic }),
            "[Timer]"
        );
        assert_eq!(placeholder(TextLink::CLOCK), "[Clock]");
    }

    /// A box linked to a timer, with the words a box linked before this change kept: the
    /// timer's name.
    fn timer_box(id: sp_model::Uuid, format: TimerFormat) -> Object {
        let mut object = Object::text(Role::primary(), "[Timer: Sermon]");
        object.link = Some(TextLink::Timer { id, format });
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
        showing_next.link = Some(TextLink::NextSlide);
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
            object.link = Some(TextLink::Timer { id: timers[0].id, format });
            object
        });
        let slide = Slide::new(boxes.to_vec());
        let filled = fill(&slide, &Values { timers: &timers, ..Values::default() });
        assert_eq!(filled.objects[0].as_text(), Some("65:09"));
        assert_eq!(filled.objects[1].as_text(), Some("3909"));
    }
}
