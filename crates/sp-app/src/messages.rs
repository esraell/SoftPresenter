//! Messages: short notices shown over the slides on the audience screens, such as "Parents of
//! child 12, please come to the nursery". A message's words can hold tokens that are filled in
//! as it is shown: `{Clock}` for the time, `{Timer: name}` for a timer. Messages are kept in
//! `messages.json`.

use std::time::Instant;

use serde::{Deserialize, Serialize};
use sp_model::{Align, Object, Rgba, Role, Slide, SlideRect, TextStyle, Uuid, VAlign};

use crate::i18n::{t, tf};
use crate::timers::Timer;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: Uuid,
    pub name: String,
    pub text: String,
    /// Taken off the screen by itself after this many seconds; `None` waits to be cleared.
    #[serde(default)]
    pub dismiss_after: Option<u32>,
    /// Where and how the message is drawn.
    #[serde(default)]
    pub look: Look,
    /// The message kept by the Messages tab's typing field and by `sp message show --text`.
    /// This mark finds it even if its name is changed. A copy of it is an ordinary message.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quick: bool,
}

impl Message {
    pub fn new(name: String) -> Message {
        Message {
            id: Uuid::new_v4(),
            name,
            text: String::new(),
            dismiss_after: None,
            look: Look::default(),
            quick: false,
        }
    }

    /// A copy with an id of its own.
    pub fn duplicate(&self) -> Message {
        Message {
            id: Uuid::new_v4(),
            name: tf("tools.copy_name", "{name} copy", &[("name", &self.name)]),
            quick: false,
            ..self.clone()
        }
    }
}

/// The name a new message for words shown once is given, in the language set.
pub(crate) fn quick_message_name() -> &'static str {
    crate::i18n::tg("tools.message.quick.name", "Quick message")
}

/// The place of the message words shown once are kept as, made (named in the language set) when
/// there is none.
pub fn quick_message(messages: &mut Vec<Message>) -> usize {
    if let Some(at) = messages.iter().position(|message| message.quick) {
        return at;
    }
    messages.push(Message { quick: true, ..Message::new(quick_message_name().to_owned()) });
    messages.len() - 1
}

/// Words typed to show once, as the Messages tab's field shows them (and `message show --text`):
/// kept in the message for them ([`quick_message`]), trimmed, in a band at the foot of the
/// screens, staying until they are taken off. Returns that message's place.
pub fn typed_message(messages: &mut Vec<Message>, words: &str) -> usize {
    let at = quick_message(messages);
    let message = &mut messages[at];
    message.text = words.trim().to_owned();
    message.look = Look::BottomBand;
    message.dismiss_after = None;
    at
}

/// The name every earlier version gave the message words shown once are kept as, which found it
/// by that name. Only a file from before the mark is read for it (see [`adopt_quick_message`]).
const QUICK_MESSAGE_BEFORE: &str = "Quick message";

/// Messages saved before the message for words shown once was marked: the one with the name it
/// was always given becomes that message, keeping its name.
fn adopt_quick_message(messages: &mut [Message]) {
    if !messages.iter().any(|message| message.quick)
        && let Some(message) = messages.iter_mut().find(|message| message.name == QUICK_MESSAGE_BEFORE)
    {
        message.quick = true;
    }
}

/// Where and how a message is drawn over the slides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// A dark band across the bottom of the screen.
    #[default]
    BottomBand,
    /// A dark band across the top of the screen.
    TopBand,
    /// A dark box in the middle of the screen, in larger words.
    Centre,
    /// Words on a dark strip in the lower left, like a name caption.
    LowerThird,
    /// Small outlined words along the bottom edge, with no band.
    Caption,
}

impl Look {
    #[cfg(test)]
    const ALL: [Look; 5] = [Look::BottomBand, Look::TopBand, Look::Centre, Look::LowerThird, Look::Caption];

    pub fn name(self) -> &'static str {
        match self {
            Look::BottomBand => t("dash.message.look.band", "Band"),
            Look::TopBand => t("tools.message.look.top", "Band at the Top"),
            Look::Centre => t("dash.message.look.box", "Box"),
            Look::LowerThird => t("dash.message.look.lower_third", "Lower third"),
            Look::Caption => t("dash.message.look.caption", "Caption"),
        }
    }
}

/// A look by the word the command line gives it: the three the Messages tab offers.
pub fn look_named(word: &str) -> Option<Look> {
    match word.trim().to_lowercase().replace('-', "_").as_str() {
        "band" | "bottom_band" => Some(Look::BottomBand),
        "box" | "centre" | "center" => Some(Look::Centre),
        "lower_third" => Some(Look::LowerThird),
        _ => None,
    }
}

/// The word the command line gives a look (`look_named` reads the first three back).
pub fn look_word(look: Look) -> &'static str {
    match look {
        Look::BottomBand => "band",
        Look::Centre => "box",
        Look::LowerThird => "lower_third",
        Look::TopBand => "top_band",
        Look::Caption => "caption",
    }
}

/// The token for the time of day.
pub const CLOCK_TOKEN: &str = "{Clock}";

/// The token for a timer's value.
pub fn timer_token(name: &str) -> String {
    format!("{{Timer: {name}}}")
}

/// Writes a timer's new name into every message that shows it, so `{Timer: old}` becomes
/// `{Timer: new}`. Returns true when a message changed.
pub fn rename_timer(messages: &mut [Message], old: &str, new: &str) -> bool {
    let (was, now) = (timer_token(old), timer_token(new));
    let mut changed = false;
    for message in messages.iter_mut().filter(|message| message.text.contains(&was)) {
        message.text = message.text.replace(&was, &now);
        changed = true;
    }
    changed
}

/// True when the words have a token whose value changes as time passes.
pub fn has_tokens(text: &str) -> bool {
    text.contains(CLOCK_TOKEN) || text.contains("{Timer:")
}

/// The words with each token replaced by its value now: `{Clock}` the time of `clock`, on a
/// 12-hour or 24-hour clock as the computer is set, as a linked clock on Automatic shows it.
pub fn fill_in(
    text: &str,
    timers: &[Timer],
    now: Instant,
    seconds_into_day: u32,
    clock: crate::clock::Reading,
) -> String {
    let mut out = text.replace(CLOCK_TOKEN, &clock.text(Some(sp_model::ClockFormat::AUTOMATIC)));
    for timer in timers {
        let token = timer_token(&timer.name);
        if out.contains(&token) {
            out = out.replace(&token, &timer.text(now, seconds_into_day));
        }
    }
    out
}

/// A message as a layer over the slide, drawn in its look.
pub fn slide(words: &str, look_of: Look) -> Slide {
    let builtin = sp_model::Theme::builtin();
    let mut look = builtin.templates[0].boxes[0].clone();
    look.size = 60.0;
    look.min_size = 28.0;
    look.weight = 600;
    look.fill = Rgba::WHITE;
    look.align = Align::Center;
    look.valign = VAlign::Middle;
    look.outline_width = 0.0;
    look.shadow = false;
    look.margins = [60.0, 16.0, 60.0, 16.0];
    let band = Some(Rgba { r: 0, g: 0, b: 0, a: 200 });
    let (frame, fill) = match look_of {
        Look::BottomBand => (SlideRect { x: 0.0, y: 890.0, w: 1920.0, h: 190.0 }, band),
        Look::TopBand => (SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 190.0 }, band),
        Look::Centre => {
            look.size = 84.0;
            (SlideRect { x: 260.0, y: 340.0, w: 1400.0, h: 400.0 }, Some(Rgba { r: 12, g: 12, b: 14, a: 242 }))
        }
        Look::LowerThird => {
            look.align = Align::Left;
            look.size = 54.0;
            (SlideRect { x: 80.0, y: 820.0, w: 1100.0, h: 150.0 }, band)
        }
        Look::Caption => {
            look.size = 40.0;
            look.shadow = true;
            look.outline_width = 3.0;
            (SlideRect { x: 0.0, y: 980.0, w: 1920.0, h: 90.0 }, None)
        }
    };
    let mut object = Object::text(Role("message".to_owned()), words);
    object.frame = Some(frame);
    object.fill = fill;
    if let Some(style) = object.text_style_mut() {
        *style = TextStyle::all(&look);
    }
    Slide::new(vec![object])
}

fn file() -> Option<std::path::PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("messages.json"))
}

/// The messages as last saved, with the message for words shown once among them; and a file
/// there that couldn't be read, kept aside (`whole_file`).
pub fn load() -> (Vec<Message>, Option<crate::whole_file::Unread>) {
    let (mut messages, unread) = file().map_or((Vec::new(), None), |path| load_from(&path));
    adopt_quick_message(&mut messages);
    (messages, unread)
}

fn load_from(path: &std::path::Path) -> (Vec<Message>, Option<crate::whole_file::Unread>) {
    crate::whole_file::read_or_default(path, crate::whole_file::What::Messages, |text| {
        serde_json::from_str(text).map_err(|e| e.to_string())
    })
}

/// The messages' file and what goes in it, for the library's writer to write (`writer`), paced (`writer::Paced`). The
/// error is a plain sentence.
pub fn to_save(messages: &[Message]) -> Result<crate::writer::Save, String> {
    let path = file()
        .ok_or_else(|| t("media.no_place", "Could not find where to keep settings on this computer.").to_owned())?;
    Ok(to_save_at(path, messages))
}

fn to_save_at(path: std::path::PathBuf, messages: &[Message]) -> crate::writer::Save {
    let text = serde_json::to_string_pretty(messages).unwrap_or_default();
    crate::whole_file::settings_save(path, crate::whole_file::What::Messages, text.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_words_show_in_the_band_and_stay_whatever_look_the_message_had() {
        let mut messages = Vec::new();
        let at = quick_message(&mut messages);
        messages[at].look = Look::Centre;
        messages[at].dismiss_after = Some(10);
        assert_eq!(typed_message(&mut messages, "  Parents to the nursery, please  "), at);
        let message = &messages[at];
        assert_eq!(message.text, "Parents to the nursery, please");
        assert_eq!(message.look, Look::BottomBand);
        assert_eq!(message.dismiss_after, None, "it stays until taken off");
        assert_eq!(messages.len(), 1, "the same message, not another");
    }

    #[test]
    fn a_messages_file_that_cant_be_read_is_kept_aside_and_never_saved_over() {
        let good = serde_json::to_string_pretty(&vec![Message::new("Parking".to_owned())]).unwrap();
        crate::whole_file::tests::check_loader(
            "messages.json",
            crate::whole_file::What::Messages,
            good.as_bytes(),
            |path| load_from(path).1,
            |path| crate::whole_file::tests::written(to_save_at(path.to_owned(), &[])),
        );
    }

    #[test]
    fn the_message_for_words_shown_once_is_found_by_its_mark_not_its_name() {
        use crate::i18n::{Language, with_language};
        // Made when there is none, named in the language set.
        let mut messages = vec![Message::new("Parking".to_owned())];
        let at = with_language(Language::Spanish, || quick_message(&mut messages));
        assert_eq!((at, messages[at].name.as_str(), messages[at].quick), (1, "Mensaje rápido", true));
        // Renamed, it is still the one, in any language; and its name is the one shown.
        messages[1].name = "Announcements".to_owned();
        assert_eq!(with_language(Language::English, || quick_message(&mut messages)), 1);
        assert_eq!(messages[1].name, "Announcements");
        // A copy of it is an ordinary message.
        let copy = messages[1].duplicate();
        assert!(!copy.quick);
        // Saved and read again, it keeps the mark.
        let read: Vec<Message> = serde_json::from_str(&serde_json::to_string(&messages).unwrap()).unwrap();
        assert!(read[1].quick && !read[0].quick);
        // Messages saved before the mark: the one called "Quick message" becomes it, by name,
        // once, and keeps its name; a message of that name made since is not taken.
        let mut before = vec![Message::new("Quick message".to_owned()), Message::new("Other".to_owned())];
        adopt_quick_message(&mut before);
        assert!(before[0].quick && !before[1].quick);
        let mut marked =
            vec![Message::new("Quick message".to_owned()), Message { quick: true, ..Message::new("Mine".to_owned()) }];
        adopt_quick_message(&mut marked);
        assert!(!marked[0].quick);
        let mut empty = Vec::new();
        let at = with_language(Language::English, || quick_message(&mut empty));
        assert_eq!(empty[at].name, "Quick message");
    }

    #[test]
    fn a_timers_new_name_is_written_into_the_messages_that_show_it() {
        let mut messages = vec![Message::new("A".to_owned()), Message::new("B".to_owned())];
        messages[0].text = format!("{} then {}", timer_token("Sermon"), timer_token("Sermon"));
        messages[1].text = format!("{} at {CLOCK_TOKEN}", timer_token("Sermon notes"));
        assert!(rename_timer(&mut messages, "Sermon", "Talk"));
        assert_eq!(messages[0].text, "{Timer: Talk} then {Timer: Talk}");
        assert_eq!(messages[1].text, "{Timer: Sermon notes} at {Clock}", "another timer's token is left");
        assert!(!rename_timer(&mut messages, "Sermon", "Talk"), "nothing left to change");
    }

    /// The Remote Control page says beside a message's words how the time and a timer are written: each
    /// is one the app fills in, or the audience would read it as it was typed.
    #[test]
    fn what_the_phone_page_teaches_for_a_message_is_filled_in() {
        let page = include_str!("remote/page/app.js");
        let hint = page.split_once("'What the screens say. ").and_then(|(_, rest)| rest.split_once('\''));
        let (hint, _) = hint.expect("the hint beside a message's words");
        assert_eq!(hint.matches('{').count(), 2, "the time and a timer: {hint}");
        let clock = crate::clock::Reading { time: jiff::civil::time(15, 4, 5, 0), twelve: false };
        let filled = fill_in(hint, &[Timer::new("Name".to_owned())], Instant::now(), 0, clock);
        assert_eq!(filled, "15:04 is the time; 00:05:00 is a timer.");
        // Its preview fills in the same two, and leaves any other as the screens do.
        assert!(page.contains(r"m.text.replace(/\{Clock\}/g") && page.contains(r"/\{Timer: ([^}]+)\}/g"));
    }

    #[test]
    fn the_clock_in_a_message_follows_the_computers_twelve_or_twenty_four_hours() {
        let time = jiff::civil::time(15, 4, 5, 0);
        let said = |twelve| fill_in("It is {Clock}", &[], Instant::now(), 0, crate::clock::Reading { time, twelve });
        assert_eq!(said(false), "It is 15:04", "a computer on a 24-hour clock");
        assert_eq!(said(true), "It is 3:04", "and on a 12-hour one");
    }

    #[test]
    fn tokens_are_filled_in_with_the_time_and_timers() {
        let now = Instant::now();
        let timer = Timer::new("Service".to_owned());
        let text = format!("Starts in {} · it is {CLOCK_TOKEN}", timer_token("Service"));
        assert!(has_tokens(&text));
        let clock = crate::clock::Reading::now(true);
        let filled = fill_in(&text, &[timer], now, 0, clock);
        assert!(filled.starts_with("Starts in 00:05:00 · it is "), "{filled}");
        assert!(!filled.contains('{'));
        assert!(!has_tokens("Welcome"));
        assert_eq!(fill_in("Welcome", &[], now, 0, clock), "Welcome");
        // A message is one box, in a band along the bottom unless its look says otherwise.
        let band = slide("Welcome", Look::default());
        assert_eq!(band.objects.len(), 1);
        assert!(band.objects[0].frame.is_some_and(|frame| frame.y > 800.0));
        for look in Look::ALL {
            let drawn = slide("Welcome", look);
            let frame = drawn.objects[0].frame.unwrap();
            assert!(frame.x >= 0.0 && frame.y >= 0.0 && frame.x + frame.w <= 1920.0 && frame.y + frame.h <= 1080.0);
        }
        assert!(slide("Welcome", Look::TopBand).objects[0].frame.is_some_and(|frame| frame.y == 0.0));
        let copy = Message::new("M".to_owned()).duplicate();
        assert_eq!(copy.name, "M copy");
        let saved = vec![Message { text: "Hi".to_owned(), dismiss_after: Some(10), ..Message::new("M".to_owned()) }];
        assert_eq!(serde_json::from_str::<Vec<Message>>(&serde_json::to_string(&saved).unwrap()).unwrap(), saved);
    }
}
