//! Settings the window keeps that `settings set` reaches besides its own, and a song's Loop to
//! First Slide, each carried out as the window's control is:
//!
//! - the end of a song's mark's look (Settings › Slides › Change how it looks…, which is the main
//!   theme's): `end_look_mark=`, `end_look_size=`, `end_look_colour=`, `end_look_place=`,
//!   `end_look_under=`, given to the main theme as the look window gives it
//!   (`ThemeRequest::EndLook`), only in the steps and colours that window offers;
//! - the church's languages (the setup's Languages step): `church_languages=ru,en`, top first,
//!   kept and followed by the Free Songbooks and Bibles windows as the step's Continue keeps them;
//! - `song loop SONG on|off`: the song menu's Loop to First Slide.

use sp_model::{EndLook, EndMark, EndPlace, EndUnder, Rgba};

use crate::control::Reply;
use crate::end_look::COLOURS;

/// A mark's word on the command line, in the order the look window offers them.
fn mark_word(mark: EndMark) -> &'static str {
    match mark {
        EndMark::Star => "star",
        EndMark::Dash => "dash",
        EndMark::Degree => "degree",
        EndMark::Bullet => "bullet",
        EndMark::Dot => "dot",
        EndMark::SmallSquare => "small-square",
        EndMark::Square => "square",
    }
}

/// A colour as `#RRGGBB`.
fn hex(colour: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", colour.r, colour.g, colour.b)
}

/// The look with one `end_look_…` setting given, and what it says of it; `None` for a key that
/// isn't one of them. Only what the look window offers: its seven marks (by word or the mark
/// itself), its sizes (40 to 160 in tens), the words' colour or one of its eight, under the words
/// or at the bottom, and under each language's words or the last only.
pub(crate) fn end_look_set(look: EndLook, key: &str, value: &str) -> Option<Result<(EndLook, String), String>> {
    let typed = value.trim().to_lowercase();
    let done = |look: EndLook, said: String| Some(Ok((look, said)));
    match key {
        "end_look_mark" => {
            let found = EndMark::ALL
                .into_iter()
                .find(|mark| mark_word(*mark) == typed.replace('_', "-") || mark.glyph().to_string() == value.trim());
            match found {
                Some(mark) => done(EndLook { mark, ..look }, format!("end mark {}", mark_word(mark))),
                None => Some(Err(format!("end_look_mark is {}, not {value}.", EndMark::ALL.map(mark_word).join(", ")))),
            }
        }
        "end_look_size" => {
            let size = typed
                .trim_end_matches('%')
                .parse::<u16>()
                .ok()
                .filter(|size| (EndLook::SMALLEST..=EndLook::LARGEST).contains(size) && size % EndLook::STEP == 0);
            match size {
                Some(size) => done(EndLook { size, ..look }, format!("end mark size {size}%")),
                None => Some(Err(format!(
                    "end_look_size is {} to {} in steps of {} (the words' size is 100), not {value}.",
                    EndLook::SMALLEST,
                    EndLook::LARGEST,
                    EndLook::STEP
                ))),
            }
        }
        "end_look_colour" | "end_look_color" => {
            if matches!(typed.as_str(), "words" | "same" | "none") {
                return done(EndLook { colour: None, ..look }, "end mark in the words' colour".to_owned());
            }
            let wanted = if typed.starts_with('#') { typed.clone() } else { format!("#{typed}") };
            match COLOURS.into_iter().find(|colour| hex(*colour) == wanted) {
                Some(colour) => done(EndLook { colour: Some(colour), ..look }, format!("end mark colour {wanted}")),
                None => Some(Err(format!(
                    "end_look_colour is words or one of {}, not {value}.",
                    COLOURS.map(hex).join(", ")
                ))),
            }
        }
        "end_look_place" => match typed.as_str() {
            "under" => done(EndLook { place: EndPlace::Under, ..look }, "end mark under the words".to_owned()),
            "bottom" => done(EndLook { place: EndPlace::Bottom, ..look }, "end mark at the bottom".to_owned()),
            _ => Some(Err(format!("end_look_place is under or bottom, not {value}."))),
        },
        "end_look_under" => match typed.as_str() {
            "each" => done(
                EndLook { under: EndUnder::EachLanguage, ..look },
                "end mark under each language's words".to_owned(),
            ),
            "last" => {
                done(EndLook { under: EndUnder::LastWords, ..look }, "end mark under the last words only".to_owned())
            }
            _ => Some(Err(format!("end_look_under is each or last, not {value}."))),
        },
        _ => None,
    }
}

/// The look as `sp settings` says it.
pub(crate) fn end_look_words(look: &EndLook) -> String {
    format!(
        "end mark look: {}, {}%, {}, {}, {}",
        mark_word(look.mark),
        look.size,
        look.colour.map_or("the words' colour".to_owned(), hex),
        match look.place {
            EndPlace::Under => "under the words",
            EndPlace::Bottom => "at the bottom",
        },
        match look.under {
            EndUnder::EachLanguage => "under each language's words",
            EndUnder::LastWords => "under the last words only",
        }
    )
}

/// The church's languages as typed (`ru,en`, top first), each one the setup's Languages step
/// offers, none twice.
pub(crate) fn church_languages_typed(value: &str) -> Result<Vec<String>, String> {
    let offered = crate::setup::LANGUAGES;
    let mut out: Vec<String> = Vec::new();
    for code in value.split([',', ' ']).map(|code| code.trim().to_lowercase()).filter(|code| !code.is_empty()) {
        if !offered.contains(&code.as_str()) {
            return Err(format!("church_languages are of {}, not {code}.", offered.join(", ")));
        }
        if !out.contains(&code) {
            out.push(code);
        }
    }
    if out.is_empty() {
        return Err(format!(
            "Give the church's languages, top first, of {}: church_languages=ru,en",
            offered.join(", ")
        ));
    }
    Ok(out)
}

impl crate::App {
    /// The main theme's end of song look, given as the look window gives it, so the theme is
    /// written as a change there is and the screens take it at once.
    pub(crate) fn give_end_look(&mut self, look: EndLook) {
        let Some(id) = self.themes.get(self.songs_theme).map(|theme| theme.id) else { return };
        self.with_state(|state| state.theme_request = Some(crate::home::ThemeRequest::EndLook(id, look)));
        self.handle_themes();
    }

    /// The main theme's end of song look now.
    pub(crate) fn end_look_now(&self) -> EndLook {
        self.themes.get(self.songs_theme).map(|theme| theme.end_look).unwrap_or_default()
    }

    /// The church's languages kept, and followed by the Free Songbooks and Bibles windows, as the
    /// setup's Languages step keeps them when it is passed.
    pub(crate) fn keep_church_languages(&mut self, languages: Vec<String>) {
        crate::songbooks::set_church_languages(&languages);
        self.with_state(|state| state.church_languages = languages);
    }

    /// `song loop SONG on|off`: Loop to First Slide (Next on the last slide goes back to the
    /// first), as the song menu's switch, undone with `undo`.
    pub(crate) fn song_loop(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "song loop SONG on|off";
        let [song, on] = words else { return Err(usage.to_owned()) };
        let on = match on.to_lowercase().as_str() {
            "on" | "yes" => true,
            "off" | "no" => false,
            _ => return Err(usage.to_owned()),
        };
        let at = self.find_song(song)?;
        let presentation = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
        if presentation.loops != on {
            self.with_state(|state| state.song_loop_request = Some(at));
            self.handle_song_loop();
        }
        let loops = self.show.presentations().get(at).is_some_and(|song| song.loops);
        if loops != on {
            return Err(format!("{}'s Loop to First Slide could not be changed.", presentation.title));
        }
        Ok(Reply::with(
            if on {
                format!("{} loops: Next on its last slide goes back to the first.", presentation.title)
            } else {
                format!("{} doesn't loop: Next on its last slide goes on.", presentation.title)
            },
            serde_json::json!({ "loops": loops }),
        ))
    }

    /// The transition a slide's new one takes its direction from, unless one is typed: its own,
    /// else its song's, else the one under the slides, as the slide menu's picker starts.
    pub(crate) fn slide_transition_was(&self, song: &str, number: &str) -> Option<sp_model::Transition> {
        let at = self.find_song_as_is(song).ok()?;
        let presentation = self.show.presentations().get(at)?;
        let own = number
            .parse::<usize>()
            .ok()
            .and_then(|n| presentation.slide(n.checked_sub(1)?))
            .and_then(|(_, slide)| slide.transition);
        own.or(presentation.transition).or(self.running.as_ref().map(|running| running.home_state.transition))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(look: EndLook, key: &str, value: &str) -> Result<EndLook, String> {
        end_look_set(look, key, value).expect("an end look key").map(|(look, _)| look)
    }

    #[test]
    fn the_end_look_takes_only_what_its_window_offers() {
        let usual = EndLook::default();
        assert_eq!(set(usual, "end_look_mark", "bullet").unwrap().mark, EndMark::Bullet);
        assert_eq!(set(usual, "end_look_mark", "\u{2022}").unwrap().mark, EndMark::Bullet);
        assert_eq!(set(usual, "end_look_mark", "small_square").unwrap().mark, EndMark::SmallSquare);
        assert!(set(usual, "end_look_mark", "heart").unwrap_err().contains("star, dash"));
        assert_eq!(set(usual, "end_look_size", "120").unwrap().size, 120);
        assert_eq!(set(usual, "end_look_size", "40%").unwrap().size, 40);
        for size in ["125", "30", "170", "big"] {
            assert!(set(usual, "end_look_size", size).is_err(), "{size}");
        }
        assert_eq!(set(usual, "end_look_colour", "#FFC400").unwrap().colour, Some(COLOURS[4]));
        assert_eq!(set(usual, "end_look_colour", "ffc400").unwrap().colour, Some(COLOURS[4]));
        let amber = EndLook { colour: Some(COLOURS[4]), ..usual };
        assert_eq!(set(amber, "end_look_colour", "words").unwrap().colour, None);
        assert!(set(usual, "end_look_colour", "#123456").unwrap_err().contains("#ffc400"));
        assert_eq!(set(usual, "end_look_place", "bottom").unwrap().place, EndPlace::Bottom);
        assert_eq!(set(usual, "end_look_under", "last").unwrap().under, EndUnder::LastWords);
        assert!(set(usual, "end_look_under", "first").is_err());
        assert!(end_look_set(usual, "end_mark", "on").is_none(), "not an end look key");
        // A change keeps the rest of the look.
        let changed = set(amber, "end_look_size", "60").unwrap();
        assert_eq!((changed.colour, changed.mark), (amber.colour, amber.mark));
        assert_eq!(
            end_look_words(&EndLook::default()),
            "end mark look: star, 80%, the words' colour, under the words, under each language's words"
        );
    }

    #[test]
    fn church_languages_are_the_steps_own_top_first() {
        assert_eq!(church_languages_typed("ru,en").unwrap(), ["ru", "en"]);
        assert_eq!(church_languages_typed(" UK, uk ,de").unwrap(), ["uk", "de"]);
        assert!(church_languages_typed("fr").unwrap_err().contains("en, es, ru, uk, de"));
        assert!(church_languages_typed(",").is_err());
    }
}
