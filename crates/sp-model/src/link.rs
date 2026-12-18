//! Linked text: a text box that shows something that changes, such as the time or a timer,
//! instead of the words typed in it.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::StageWords;

/// Which parts of a timer's value a linked text box shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerFormat {
    #[default]
    Automatic,
    HoursMinutesSeconds,
    MinutesSeconds,
    MinutesOnly,
    SecondsOnly,
}

/// Which hour cycle a clock uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockHours {
    #[default]
    Automatic,
    TwelveHour,
    TwentyFourHour,
}

/// How a clock box shows the time of day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClockFormat {
    pub hours: ClockHours,
    pub seconds: bool,
}

impl ClockFormat {
    pub const AUTOMATIC: Self = Self { hours: ClockHours::Automatic, seconds: false };
    pub const LEGACY: Self = Self { hours: ClockHours::TwelveHour, seconds: false };
}

/// A timer's id as a link to it keeps it: `None` is the first timer that is running. That is
/// written as the nil id, so a build from before it reads the link and finds no such timer (it
/// shows nothing there), rather than failing to read the file.
mod timer_id {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use uuid::Uuid;

    pub fn serialize<S: Serializer>(id: &Option<Uuid>, to: S) -> Result<S::Ok, S::Error> {
        id.unwrap_or(Uuid::nil()).serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Uuid>, D::Error> {
        let id = Uuid::deserialize(from)?;
        Ok((!id.is_nil()).then_some(id))
    }
}

/// What a linked text box shows, and how. The settings each link has are written only when they
/// are not the usual ones, so a box saved with those reads as before anywhere; a build from
/// before a setting reads the link and leaves the setting out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "TextLink", tag = "to", rename_all = "snake_case")]
pub enum TextLink {
    /// The time of day.
    Clock {
        // Omitted by older linked clocks, which always drew unpadded 12-hour time.
        // The inspector shows that same 12-hour format with seconds off.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<ClockFormat>,
    },
    /// Today's date.
    Date,
    /// A timer's time: the timer by its id, running or not, or (`None`) the first timer that is
    /// running, and nothing while none is.
    Timer {
        #[serde(with = "timer_id")]
        id: Option<Uuid>,
        #[serde(default)]
        format: TimerFormat,
    },
    /// Live values: the box's own words, with each field in them (`{fundraiser.raised:money}`)
    /// showing that part of a value now. Written as a link to a timer with [`FIELDS_ID`], which
    /// no timer has, so a build from before it reads the file and shows nothing there.
    #[serde(skip)]
    Fields,
    /// The title of the song on screen.
    SongTitle,
    /// The group of the slide on screen.
    Group,
    /// The label of the slide on screen.
    SlideLabel,
    /// The words of the next slide: which of a song's languages, and which of a Bible passage's
    /// translations.
    NextSlide {
        #[serde(default, skip_serializing_if = "StageWords::is_all")]
        songs: StageWords,
        #[serde(default, skip_serializing_if = "StageWords::is_all")]
        bible: StageWords,
    },
    /// The notes of the slide on screen: their first `lines` lines, or all of them for 0.
    Notes {
        #[serde(default, skip_serializing_if = "is_zero")]
        lines: u8,
    },
    /// The stage message, while it is showing.
    StageMessage,
    /// The song's copyright line.
    Copyright,
}

/// The id a box with live value fields is written with, as a link to a timer: no timer has it, so
/// a build from before fields reads the box and shows nothing in it. One that writes the box again
/// keeps this id, and it still reads as fields here.
pub const FIELDS_ID: Uuid = Uuid::from_u128(0x6669_656c_6473_4c69_7665_5661_6c75_6573);

impl Serialize for TextLink {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match *self {
            Self::Fields => {
                TextLink::serialize(&Self::Timer { id: Some(FIELDS_ID), format: TimerFormat::Automatic }, to)
            }
            _ => TextLink::serialize(self, to),
        }
    }
}

impl<'de> Deserialize<'de> for TextLink {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        Ok(match TextLink::deserialize(from)? {
            Self::Timer { id: Some(id), .. } if id == FIELDS_ID => Self::Fields,
            link => link,
        })
    }
}

fn is_zero(lines: &u8) -> bool {
    *lines == 0
}

/// What live values change on an object besides a text box's words (which its fields give,
/// [`TextLink::Fields`]): the picture a picture shows, how much of a shape is drawn, and whether
/// the object shows at all. Each is a value's path (`testimonial.photo`). The object keeps its
/// place, look and builds from the editor; only these come from the data.
///
/// Written only when set, as `value_links`, which a build from before it leaves unread: there
/// the object shows as the editor made it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ValueLinks {
    /// For a picture: the picture value it shows in place of its own file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// For a shape: how much of its width is drawn, from its left (its right when flipped), as
    /// a share from 0 to 1. A progress bar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<FillLink>,
    /// For any object: it shows only while this part of a value holds something (not empty, and
    /// not `false`, `0`, `no` or `off`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_when: Option<String>,
}

impl ValueLinks {
    /// True when it links nothing.
    pub fn is_empty(&self) -> bool {
        self.picture.is_none() && self.fill.is_none() && self.show_when.is_none()
    }

    /// Every path it names.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        let fill = self.fill.iter().flat_map(|fill| std::iter::once(fill.value.as_str()).chain(fill.out_of.as_deref()));
        self.picture.as_deref().into_iter().chain(fill).chain(self.show_when.as_deref())
    }
}

/// How full a shape is: one value's number as the share itself (0 to 1), or that number out of
/// another's (`fundraiser.raised` out of `fundraiser.goal`). Written `A` or `A / B`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FillLink {
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_of: Option<String>,
}

impl FillLink {
    /// `A` or `A / B` (spaces around the slash or not), each a path. `None` for anything else.
    pub fn parse(text: &str) -> Option<FillLink> {
        let mut parts = text.split('/').map(str::trim);
        let value = parts.next().filter(|part| crate::values::parse_path(part).is_ok())?;
        let out_of = match parts.next() {
            None => None,
            Some(part) => Some(part).filter(|part| crate::values::parse_path(part).is_ok())?.into(),
        };
        if parts.next().is_some() {
            return None;
        }
        Some(FillLink { value: value.to_owned(), out_of: out_of.map(str::to_owned) })
    }

    /// As it is typed: `A` or `A / B`.
    pub fn words(&self) -> String {
        match &self.out_of {
            Some(out_of) => format!("{} / {out_of}", self.value),
            None => self.value.clone(),
        }
    }
}

impl TextLink {
    pub const CLOCK: Self = Self::Clock { format: Some(ClockFormat::AUTOMATIC) };
    /// The next slide's words, every language of them.
    pub const NEXT_SLIDE: Self = Self::NextSlide { songs: StageWords::All, bible: StageWords::All };
    /// The slide's notes, all of them.
    pub const NOTES: Self = Self::Notes { lines: 0 };
    /// The first timer that is running.
    pub const FIRST_TIMER: Self = Self::Timer { id: None, format: TimerFormat::Automatic };
    /// The most lines of the notes a box can be set to show (0 shows them all).
    pub const MOST_LINES: u8 = 40;

    /// The links that need nothing more to choose, in menu order. A timer is chosen by name, and
    /// live value fields are typed in the box's words.
    pub const SIMPLE: [TextLink; 9] = [
        Self::CLOCK,
        TextLink::Date,
        TextLink::SongTitle,
        TextLink::Group,
        TextLink::SlideLabel,
        Self::NEXT_SLIDE,
        Self::NOTES,
        TextLink::StageMessage,
        TextLink::Copyright,
    ];

    pub fn name(self) -> &'static str {
        match self {
            TextLink::Clock { .. } => "Clock",
            TextLink::Date => "Date",
            TextLink::Timer { .. } => "Timer",
            TextLink::Fields => "Live values",
            TextLink::SongTitle => "Song Title",
            TextLink::Group => "Group",
            TextLink::SlideLabel => "Slide Label",
            TextLink::NextSlide { .. } => "Next Slide",
            TextLink::Notes { .. } => "Slide Notes",
            TextLink::StageMessage => "Stage Message",
            TextLink::Copyright => "Copyright",
        }
    }

    /// True when the two show the same kind of thing, whatever their settings: two clocks in
    /// different forms, two boxes showing a timer (any timer).
    pub fn same_kind(self, other: TextLink) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    /// True when what it shows changes as time passes, so the screens redraw it each second.
    pub fn ticks(self) -> bool {
        matches!(self, TextLink::Clock { .. } | TextLink::Timer { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Object;

    #[test]
    fn a_saved_timer_text_box_without_a_format_loads_as_automatic() {
        let saved = r#"{
            "id": "00000000-0000-0000-0000-000000000001",
            "name": "Countdown",
            "kind": "text",
            "text": "[Timer: Countdown]",
            "link": { "to": "timer", "id": "00000000-0000-0000-0000-000000000002" }
        }"#;
        let mut object: Object = serde_json::from_str(saved).unwrap();
        let id = Some(Uuid::from_u128(2));
        assert_eq!(object.link, Some(TextLink::Timer { id, format: TimerFormat::Automatic }));

        object.link = Some(TextLink::Timer { id, format: TimerFormat::SecondsOnly });
        let saved = serde_json::to_string(&object).unwrap();
        assert_eq!(serde_json::from_str::<Object>(&saved).unwrap(), object);
    }

    /// How dev.33 read a link (the last version before links had settings): every link written
    /// now must still read there, or it would set the whole file aside.
    #[derive(Debug, PartialEq, Deserialize)]
    #[serde(tag = "to", rename_all = "snake_case")]
    enum Dev33Link {
        Clock,
        Date,
        Timer {
            id: Uuid,
            #[serde(default)]
            format: TimerFormat,
        },
        SongTitle,
        Group,
        SlideLabel,
        NextSlide,
        Notes,
        StageMessage,
        Copyright,
    }

    #[test]
    fn a_box_with_fields_reads_in_an_older_build_and_back() {
        let saved = serde_json::to_string(&TextLink::Fields).unwrap();
        assert_eq!(serde_json::from_str::<TextLink>(&saved).unwrap(), TextLink::Fields);
        // dev.33 (and every build since) reads a timer no timer has, and shows nothing.
        let old = serde_json::from_str::<Dev33Link>(&saved).unwrap();
        assert_eq!(old, Dev33Link::Timer { id: FIELDS_ID, format: TimerFormat::Automatic });
        assert_ne!(FIELDS_ID, Uuid::nil(), "nil is the first running timer");
        // Written again by an older build, without its format: still fields.
        let again = format!(r#"{{"to":"timer","id":"{FIELDS_ID}"}}"#);
        assert_eq!(serde_json::from_str::<TextLink>(&again).unwrap(), TextLink::Fields);
        assert!(!TextLink::Fields.ticks());
    }

    #[test]
    fn links_with_their_settings_read_as_before_and_in_dev33() {
        let sermon = Uuid::from_u128(7);
        // Links saved before they had settings read with the usual ones, and are written as before
        // (a timer with its format, as it always was).
        for (saved, link, written) in [
            (r#"{"to":"notes"}"#, TextLink::NOTES, r#"{"to":"notes"}"#),
            (r#"{"to":"next_slide"}"#, TextLink::NEXT_SLIDE, r#"{"to":"next_slide"}"#),
            (
                r#"{"to":"timer","id":"00000000-0000-0000-0000-000000000007"}"#,
                TextLink::Timer { id: Some(sermon), format: TimerFormat::Automatic },
                r#"{"to":"timer","id":"00000000-0000-0000-0000-000000000007","format":"automatic"}"#,
            ),
        ] {
            assert_eq!(serde_json::from_str::<TextLink>(saved).unwrap(), link, "{saved}");
            assert_eq!(serde_json::to_string(&link).unwrap(), written);
        }
        // Each setting is kept, and dev.33 reads the link without it: the notes, the next slide,
        // a timer, and the first timer running (a timer it has no such one of).
        let with_settings = [
            (TextLink::Notes { lines: 3 }, Dev33Link::Notes),
            (TextLink::NextSlide { songs: StageWords::Translation, bible: StageWords::Main }, Dev33Link::NextSlide),
            (
                TextLink::Timer { id: Some(sermon), format: TimerFormat::MinutesOnly },
                Dev33Link::Timer { id: sermon, format: TimerFormat::MinutesOnly },
            ),
            (TextLink::FIRST_TIMER, Dev33Link::Timer { id: Uuid::nil(), format: TimerFormat::Automatic }),
            (
                TextLink::Timer { id: None, format: TimerFormat::SecondsOnly },
                Dev33Link::Timer { id: Uuid::nil(), format: TimerFormat::SecondsOnly },
            ),
            (TextLink::CLOCK, Dev33Link::Clock),
        ];
        for (link, old) in with_settings {
            let saved = serde_json::to_string(&link).unwrap();
            assert_eq!(serde_json::from_str::<TextLink>(&saved).unwrap(), link, "{saved}");
            assert_eq!(serde_json::from_str::<Dev33Link>(&saved).unwrap(), old, "{saved}");
        }
        // Two links of one kind, whatever their settings.
        assert!(TextLink::NOTES.same_kind(TextLink::Notes { lines: 2 }));
        assert!(TextLink::FIRST_TIMER.same_kind(TextLink::Timer { id: Some(sermon), format: TimerFormat::Automatic }));
        assert!(!TextLink::NOTES.same_kind(TextLink::NEXT_SLIDE));
    }
}
