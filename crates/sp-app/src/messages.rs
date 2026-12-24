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

/// The token for a timer's value, as the app writes it.
pub fn timer_token(name: &str) -> String {
    format!("{{Timer: {name}}}")
}

/// What a token in a message's words stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Clock,
    /// A timer by its place among the timers, or `None` when there is none of that name.
    Timer(Option<usize>),
}

/// The words after `word` at the start of `text`, in any case, with spaces around it passed over.
fn after_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let text = text.trim_start();
    let (start, rest) = text.split_at_checked(word.len())?;
    start.eq_ignore_ascii_case(word).then(|| rest.trim_start())
}

/// The longest name of a timer looked for in a message, in characters. The cards show a name on one
/// line, so no real one comes near it; and a phone may send 64 KB of `{timer:`, where each could
/// otherwise be the start of a name as long as all that follows.
const LONGEST_NAME: usize = 1000;

/// A letter as names are compared: capitals the same, and the two small forms of the Greek sigma.
fn plain_letter(letter: char) -> impl Iterator<Item = char> {
    letter.to_lowercase().map(|letter| if letter == '\u{3c2}' { '\u{3c3}' } else { letter })
}

/// A timer's name as it is compared: its words with one space between them, in plain letters.
fn plain_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().flat_map(plain_letter).collect()
}

/// Where the brace stands that ends a token, when the words before it are the timer called `plain`
/// (a [`plain_name`]). It stops at the first letter that differs, and after [`LONGEST_NAME`].
fn name_end(typed: &str, plain: &str) -> Option<usize> {
    let mut wanted = plain.chars();
    let (mut begun, mut space) = (false, false);
    for (at, letter) in typed.char_indices().take(LONGEST_NAME) {
        if letter.is_whitespace() {
            space = begun;
            continue;
        }
        if letter == '}' && wanted.as_str().is_empty() {
            return Some(at);
        }
        if space && wanted.next() != Some(' ') {
            return None;
        }
        (begun, space) = (true, false);
        if plain_letter(letter).any(|letter| wanted.next() != Some(letter)) {
            return None;
        }
    }
    None
}

/// The token `text` starts with (at its `{`), and the words after it. `None` for anything else in
/// braces, which stays as it was typed. `plain` has each timer's [`plain_name`].
///
/// A timer called exactly as typed is meant, or else the first called so but for capitals and
/// spaces.
fn token<'a>(text: &'a str, timers: &[Timer], plain: &[String]) -> Option<(Token, &'a str)> {
    let inside = text.strip_prefix('{')?;
    if let Some(rest) = after_word(inside, "clock").and_then(|rest| rest.strip_prefix('}')) {
        return Some((Token::Clock, rest));
    }
    let name = after_word(inside, "timer")?.strip_prefix(':')?;
    // A timer may have a brace in its name: the longest name that fits is the one meant.
    let fits = plain.iter().enumerate().filter_map(|(at, plain)| Some((at, name_end(name, plain)?)));
    let best =
        fits.max_by_key(|(at, end)| (*end, timers[*at].name.trim() == name[..*end].trim(), std::cmp::Reverse(*at)));
    if let Some((timer, end)) = best {
        return Some((Token::Timer(Some(timer)), &name[end + 1..]));
    }
    // One never closed ends at the next token's brace: no name of a timer, and typed words still.
    let end = name.find(['{', '}']).filter(|end| name[*end..].starts_with('}'))?;
    Some((Token::Timer(None), &name[end + 1..]))
}

/// The words with each token changed to what `each` says, or left as typed where it says `None`.
/// This is the one reader of tokens: `{Clock}` and `{Timer: name}`, in any case and with or without
/// spaces, as the Remote Control page taught `{clock}` and `{timer:name}` until 1.1.0. The page's
/// preview (`fillMessage` in `remote-page/src/core.js`) and the overlays (`filled` in
/// `remote/overlay/overlay.js`) read them the same way.
fn each_token(text: &str, timers: &[Timer], mut each: impl FnMut(Token) -> Option<String>) -> String {
    if !text.contains('{') {
        return text.to_owned();
    }
    let plain: Vec<String> = timers.iter().map(|timer| plain_name(&timer.name)).collect();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (typed, after, value) = match token(rest, timers, &plain) {
            Some((token, after)) => (&rest[..rest.len() - after.len()], after, each(token)),
            None => ("{", &rest[1..], None),
        };
        out.push_str(value.as_deref().unwrap_or(typed));
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The timers the words show, by their places.
pub fn timers_shown(text: &str, timers: &[Timer]) -> Vec<usize> {
    let mut shown = Vec::new();
    each_token(text, timers, |token| {
        if let Token::Timer(Some(at)) = token
            && !shown.contains(&at)
        {
            shown.push(at);
        }
        None
    });
    shown
}

/// Whether the words name a timer that isn't there: the screens show nothing in its place, so it is
/// said beside the words in the window.
pub fn names_no_timer(text: &str, timers: &[Timer]) -> bool {
    let mut none = false;
    each_token(text, timers, |token| {
        none |= token == Token::Timer(None);
        None
    });
    none
}

/// Writes the new name of the timer at `index`, not renamed yet, into every message that shows it,
/// so `{Timer: old}` (or `{timer:old}`) becomes `{Timer: new}`. Returns true when a message changed.
pub fn rename_timer(messages: &mut [Message], timers: &[Timer], index: usize, new: &str) -> bool {
    let mut changed = false;
    for message in messages {
        let text =
            each_token(&message.text, timers, |token| (token == Token::Timer(Some(index))).then(|| timer_token(new)));
        if text != message.text {
            message.text = text;
            changed = true;
        }
    }
    changed
}

/// True when the words have a token whose value changes as time passes. Asked without the timers,
/// so also for a timer that isn't there.
pub fn has_tokens(text: &str) -> bool {
    // A token has its end: what follows the last brace has none.
    let text = text.rfind('}').map_or("", |last| &text[..=last]);
    text.match_indices('{').any(|(at, _)| {
        let inside = &text[at + 1..];
        after_word(inside, "clock").is_some_and(|rest| rest.starts_with('}'))
            || after_word(inside, "timer").is_some_and(|rest| rest.starts_with(':'))
    })
}

/// The words with each token replaced by its value now: `{Clock}` the time of `clock`, on a
/// 12-hour or 24-hour clock as the computer is set, as a linked clock on Automatic shows it; and
/// nothing for a timer that isn't there, as a box linked to one shows nothing.
pub fn fill_in(
    text: &str,
    timers: &[Timer],
    now: Instant,
    seconds_into_day: u32,
    clock: crate::clock::Reading,
) -> String {
    each_token(text, timers, |token| {
        Some(match token {
            Token::Clock => clock.text(Some(sp_model::ClockFormat::AUTOMATIC)),
            Token::Timer(at) => {
                at.and_then(|at| timers.get(at)).map_or_else(String::new, |timer| timer.text(now, seconds_into_day))
            }
        })
    })
}

/// A message as a layer over the slide once its tokens are filled in, or none when that leaves no
/// words (only a timer that isn't there), so no empty band shows.
pub fn filled_slide(words: &str, look: Look) -> Option<Slide> {
    (!words.trim().is_empty()).then(|| slide(words, look))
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

    const CLOCK_TOKEN: &str = "{Clock}";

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
        let mut timers = vec![Timer::new("Sermon".to_owned()), Timer::new("Sermon notes".to_owned())];
        assert!(rename_timer(&mut messages, &timers, 0, "Talk"));
        assert_eq!(messages[0].text, "{Timer: Talk} then {Timer: Talk}");
        assert_eq!(messages[1].text, "{Timer: Sermon notes} at {Clock}", "another timer's token is left");
        timers[0].name = "Talk".to_owned();
        assert!(!rename_timer(&mut messages, &timers, 0, "Talk"), "nothing left to change");
        // The old forms are found too, and only what names the timer is written anew.
        messages[0].text = "{timer:talk} { TIMER :  Talk } {timer:sermon notes} {clock} {sic}".to_owned();
        assert!(rename_timer(&mut messages, &timers, 0, "A: {b}"));
        assert_eq!(messages[0].text, "{Timer: A: {b}} {Timer: A: {b}} {timer:sermon notes} {clock} {sic}");
        timers[0].name = "A: {b}".to_owned();
        assert_eq!(timers_shown(&messages[0].text, &timers), [0, 1], "and it still shows the timer");
    }

    /// The rows the phone page's check has too (`remotetest.js`): what is typed, and what the screens
    /// show with these timers.
    #[test]
    fn a_token_is_read_in_any_case_and_with_or_without_spaces() {
        let timers: Vec<Timer> = [
            ("Sermon", 60),
            ("sermon", 120),
            ("Part 1: Talk", 180),
            ("A}B", 240),
            ("A", 300),
            ("Walk  In", 360),
            ("Twin", 420),
            ("Twin", 480),
            ("\u{41f}\u{440}\u{43e}\u{43f}\u{43e}\u{432}\u{435}\u{434}\u{44c}", 540),
            ("\u{39b}\u{3bf}\u{3b3}\u{3bf}\u{3c2}", 600),
        ]
        .map(|(name, seconds)| Timer {
            kind: crate::timers::Kind::Countdown { seconds },
            ..Timer::new(name.to_owned())
        })
        .into();
        let clock = crate::clock::Reading { time: jiff::civil::time(15, 4, 5, 0), twelve: false };
        let shown = |text: &str| fill_in(text, &timers, Instant::now(), 0, clock);
        for (typed, wanted) in [
            ("{Clock} {clock} {CLOCK} { Clock }", "15:04 15:04 15:04 15:04"),
            ("{Timer: Sermon} {timer:Sermon} {TIMER : Sermon }", "00:01:00 00:01:00 00:01:00"),
            ("{Timer: sermon} {Timer: SERMON}", "00:02:00 00:01:00"),
            ("{timer:part 1: talk}", "00:03:00"),
            ("{Timer: A}B} {Timer: A} {Timer: A}, {Timer: A}", "00:04:00 00:05:00 00:05:00, 00:05:00"),
            ("{timer:walk in}{timer:Twin}", "00:06:0000:07:00"),
            ("{timer:\u{39b}\u{39f}\u{393}\u{39f}\u{3a3}}", "00:10:00"),
            ("{timer:\u{43f}\u{440}\u{43e}\u{43f}\u{43e}\u{432}\u{435}\u{434}\u{44c}}", "00:09:00"),
            // No such timer: nothing, never braces.
            ("In {Timer: Gone} now{timer:}{Timer: }", "In  now"),
            // Anything else in braces is as it was typed.
            ("{sic} {Clocks} {Timer} {Timer Sermon} {} {", "{sic} {Clocks} {Timer} {Timer Sermon} {} {"),
            ("{Timer: Sermon", "{Timer: Sermon"),
            ("{Timer: oops {Clock} {{Clock}}", "{Timer: oops 15:04 {15:04}"),
            ("\u{e9}{\u{e9}}\u{e9} {\u{e9}\u{e9}\u{e9}\u{e9}}", "\u{e9}{\u{e9}}\u{e9} {\u{e9}\u{e9}\u{e9}\u{e9}}"),
        ] {
            assert_eq!(shown(typed), wanted, "{typed}");
        }
        assert!(filled_slide(&shown("{Timer: Gone}"), Look::default()).is_none(), "no empty band");
        assert!(filled_slide(&shown("{timer:sermon}"), Look::default()).is_some());
        assert_eq!(timers_shown("{timer:TWIN} {Timer: Twin} {timer:a}b}", &timers), [6, 3], "the first of two, once");
    }

    /// What ticks is drawn again each second, in the old form too; and a timer that isn't there is
    /// known, for the window to say so.
    #[test]
    fn the_old_forms_tick_and_a_timer_that_is_gone_is_known() {
        for text in ["{clock}", "At { CLOCK }", "{timer:Sermon}", "{sic} {TIMER : A}B}", "{Timer: A{B}"] {
            assert!(has_tokens(text), "{text}");
        }
        for text in ["", "{sic}", "{Clocks}", "{Timer}", "{Timer: Sermon", "Timer: Sermon}"] {
            assert!(!has_tokens(text), "{text}");
        }
        let timers = [Timer::new("Sermon".to_owned())];
        assert!(!names_no_timer("{timer:sermon} {clock} {sic}", &timers));
        assert!(names_no_timer("{timer:sermon} {Timer: Gone}", &timers) && names_no_timer("{Timer:}", &timers));
    }

    /// Words made to be slow (a phone may send 64 KB of them, and they are kept) are read in one
    /// pass: when each `{timer:` was compared with all the words after it this took minutes. The
    /// bound is far above what a pass takes on a slow computer.
    #[test]
    fn many_tokens_never_closed_are_read_in_one_pass() {
        const LONG: usize = 64 * 1024;
        let open = "{timer:";
        let mut names: Vec<String> = (0..20).map(|n| format!("Timer {n}")).collect();
        names.push("}".repeat(LONGEST_NAME - 1));
        names.push(open.repeat(LONGEST_NAME / open.len()));
        names.push(format!("a{}", "}".repeat(LONG)));
        let timers: Vec<Timer> = names.into_iter().map(Timer::new).collect();
        let from = Instant::now();
        for text in [
            format!("{}}}", open.repeat(LONG / open.len())),
            open.repeat(LONG / open.len()),
            format!("{}{}", open.repeat(LONG / 14), "}".repeat(LONG / 2)),
            "{timer:}}}}}}}".repeat(LONG / 14),
            format!("{}}}", "{timer: a ".repeat(LONG / 10)),
            format!("{{timer:{}}}", " ".repeat(LONG)),
            "{".repeat(LONG),
        ] {
            fill_in(&text, &timers, Instant::now(), 0, crate::clock::Reading::sample(false));
            has_tokens(&text);
            names_no_timer(&text, &timers);
        }
        assert!(from.elapsed() < std::time::Duration::from_secs(30), "{:?}", from.elapsed());
        // The longest name still found, and one longer, which is no timer's.
        let name = |long: usize| [Timer::new("n".repeat(long))];
        let typed = |long: usize| format!("{{timer:{}}}", "N".repeat(long));
        assert_eq!(timers_shown(&typed(LONGEST_NAME - 1), &name(LONGEST_NAME - 1)), [0]);
        assert!(names_no_timer(&typed(LONGEST_NAME), &name(LONGEST_NAME)));
    }

    /// The page's hint beside a message's words is in every language, with both tokens as the app
    /// reads them.
    #[test]
    fn the_phone_pages_hint_keeps_its_tokens_in_every_language() {
        let page = include_str!("remote/page/app.js");
        let hint = "\"What the screens say. {Clock} is the time; {Timer: Name} is a timer.\": \"";
        let said: Vec<&str> =
            page.split(hint).skip(1).filter_map(|rest| rest.split_once('"')).map(|(said, _)| said).collect();
        assert_eq!(said.len(), 4, "{said:?}");
        for said in said {
            assert!(
                !said.starts_with("What") && said.contains(CLOCK_TOKEN) && said.contains(&timer_token("Name")),
                "{said}"
            );
            assert!(has_tokens(said) && said.matches('{').count() == 2, "{said}");
        }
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
