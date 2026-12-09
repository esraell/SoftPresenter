//! Linked text: a text box that shows something that changes, such as the time or a timer,
//! instead of the words typed in it.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "to", rename_all = "snake_case")]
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
    /// A timer's time, by the timer's id.
    Timer {
        id: Uuid,
        #[serde(default)]
        format: TimerFormat,
    },
    /// The title of the song on screen.
    SongTitle,
    /// The group of the slide on screen.
    Group,
    /// The label of the slide on screen.
    SlideLabel,
    /// The words of the next slide.
    NextSlide,
    /// The notes of the slide on screen.
    Notes,
    /// The stage message, while it is showing.
    StageMessage,
    /// The song's copyright line.
    Copyright,
}

impl TextLink {
    pub const CLOCK: Self = Self::Clock { format: Some(ClockFormat::AUTOMATIC) };

    /// The links that need nothing more to choose, in menu order. A timer is chosen by name.
    pub const SIMPLE: [TextLink; 9] = [
        Self::CLOCK,
        TextLink::Date,
        TextLink::SongTitle,
        TextLink::Group,
        TextLink::SlideLabel,
        TextLink::NextSlide,
        TextLink::Notes,
        TextLink::StageMessage,
        TextLink::Copyright,
    ];

    pub fn name(self) -> &'static str {
        match self {
            TextLink::Clock { .. } => "Clock",
            TextLink::Date => "Date",
            TextLink::Timer { .. } => "Timer",
            TextLink::SongTitle => "Song Title",
            TextLink::Group => "Group",
            TextLink::SlideLabel => "Slide Label",
            TextLink::NextSlide => "Next Slide",
            TextLink::Notes => "Slide Notes",
            TextLink::StageMessage => "Stage Message",
            TextLink::Copyright => "Copyright",
        }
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
        let id = Uuid::from_u128(2);
        assert_eq!(object.link, Some(TextLink::Timer { id, format: TimerFormat::Automatic }));

        object.link = Some(TextLink::Timer { id, format: TimerFormat::SecondsOnly });
        let saved = serde_json::to_string(&object).unwrap();
        assert_eq!(serde_json::from_str::<Object>(&saved).unwrap(), object);
    }
}
