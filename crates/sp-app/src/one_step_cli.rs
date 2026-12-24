//! Making things in one step, as the window's sheets do: `song new` with its theme, a blank
//! slide's template and a place in a playlist (New Presentation), read here once for the
//! command and for the remote page's check, so both see the same title.

use sp_model::Uuid;

use crate::control::find;

/// What `song new` was given besides its title: its words, or one blank slide (and that slide's
/// template), its theme, and a playlist (and a place in it) it goes into too.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NewOptions {
    pub words: Option<String>,
    pub blank: bool,
    pub theme: Option<String>,
    pub template: Option<String>,
    pub playlist: Option<String>,
    pub at: Option<usize>,
}

/// `song new`'s words (after `song new`) with its options taken out: the title's words (and, at
/// the computer, a file's), and the options. Each option once; `at N` only after `--playlist P`,
/// and only when a number follows (so "at" may be part of a title).
pub(crate) fn song_new_options(words: &[String]) -> Result<(Vec<String>, NewOptions), String> {
    let mut options = NewOptions::default();
    let mut rest = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let word = words[at].as_str();
        let value = || {
            words.get(at + 1).cloned().ok_or_else(|| format!("{word} needs a value after it: song new TITLE {word} …"))
        };
        let once = |given: bool| if given { Err(format!("Give {word} once.")) } else { Ok(()) };
        match word {
            "--words" => {
                once(options.words.is_some())?;
                options.words = Some(value()?);
                at += 2;
            }
            "--blank" => {
                once(options.blank)?;
                options.blank = true;
                at += 1;
            }
            "--theme" => {
                once(options.theme.is_some())?;
                options.theme = Some(value()?);
                at += 2;
            }
            "--template" => {
                once(options.template.is_some())?;
                options.template = Some(value()?);
                at += 2;
            }
            "--playlist" => {
                once(options.playlist.is_some())?;
                options.playlist = Some(value()?);
                at += 2;
                let place = words.get(at + 1).and_then(|n| n.parse::<usize>().ok());
                if words.get(at).is_some_and(|w| w.eq_ignore_ascii_case("at"))
                    && let Some(place) = place
                {
                    options.at = Some(place);
                    at += 2;
                }
            }
            _ => {
                rest.push(words[at].clone());
                at += 1;
            }
        }
    }
    if options.blank && options.words.is_some() {
        return Err("song new TITLE --blank, or song new TITLE --words TEXT".to_owned());
    }
    // As New Presentation: a template is chosen for blank slides only.
    if options.template.is_some() && !options.blank {
        return Err("--template is for a blank slide: song new TITLE --blank --template TEMPLATE".to_owned());
    }
    Ok((rest, options))
}

/// Whether the remote page's check lets `song new` by: its title is one word (quoted, spaces and
/// all) once the options are taken out, so nothing in it could be a file.
pub(crate) fn song_new_title_is_one_word(words: &[String]) -> bool {
    song_new_options(words).map_or(true, |(title, _)| title.len() <= 1)
}

/// The most a song's words given in a command may be: a long hymn's song text is a few
/// kilobytes; the socket and the pages take a request of 64 KB at most.
pub(crate) const LONGEST_WORDS: usize = 32 * 1024;

/// Where `--playlist P [at N]` puts a new song: the playlist's place among the playlists, the
/// place in it (at its end unless one is given), and its name. Asked before the song is made, so
/// a place that isn't there makes nothing.
pub(crate) fn playlist_spot(
    state: &crate::home::HomeState,
    options: &NewOptions,
) -> Result<Option<(usize, usize, String)>, String> {
    let Some(typed) = options.playlist.as_deref() else { return Ok(None) };
    let names: Vec<String> = state.services.list.iter().map(|playlist| playlist.name.clone()).collect();
    let list = find("playlist", &names, typed)?;
    let count = state.services.list[list].items.len();
    let place = options.at.unwrap_or(count + 1);
    if !(1..=count + 1).contains(&place) {
        return Err(format!("{} has {count} items; a song can go at 1 to {}.", names[list], count + 1));
    }
    Ok(Some((list, place, names[list].clone())))
}

/// What `song import` was given besides its files: a playlist (and a place in it) the songs go
/// into too, and New Presentation › Files' name and theme for slides made from a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ImportOptions {
    pub playlist: Option<String>,
    pub at: Option<usize>,
    pub name: Option<String>,
    pub theme: Option<String>,
}

impl ImportOptions {
    pub(crate) fn any(&self) -> bool {
        self.playlist.is_some() || self.name.is_some() || self.theme.is_some()
    }
}

/// Takes `--playlist P [at N]`, `--name NAME` and `--theme THEME` out of `song import`'s words.
pub(crate) fn take_import_options(words: &mut Vec<String>) -> Result<ImportOptions, String> {
    let mut options = ImportOptions::default();
    for flag in ["--playlist", "--name", "--theme"] {
        let Some(at) = words.iter().position(|w| w == flag) else { continue };
        let value = words.get(at + 1).cloned().ok_or_else(|| format!("{flag} needs a value after it."))?;
        words.drain(at..=at + 1);
        if words.iter().any(|w| w == flag) {
            return Err(format!("Give {flag} once."));
        }
        match flag {
            "--playlist" => {
                options.playlist = Some(value);
                let place = words.get(at + 1).and_then(|n| n.parse::<usize>().ok());
                if words.get(at).is_some_and(|w| w.eq_ignore_ascii_case("at"))
                    && let Some(place) = place
                {
                    options.at = Some(place);
                    words.drain(at..=at + 1);
                }
            }
            "--name" => options.name = Some(value),
            _ => options.theme = Some(value),
        }
    }
    Ok(options)
}

/// Whether a file is one New Presentation › Files makes slides from: a presentation file, a PDF,
/// or a folder of pictures.
fn makes_slides(path: &std::path::Path) -> bool {
    crate::deck::is_presentation_file(path)
        || crate::deck::is_pdf(path)
        || (path.is_dir() && crate::deck::pictures_in(path).is_some())
}

/// Where `song import … --playlist P [at N]` puts what it imports.
pub(crate) struct ImportPlace {
    list: usize,
    /// Counted from 1.
    place: usize,
    name: String,
    /// Slides being made, which go in at its end by themselves.
    slides: bool,
}

impl crate::App {
    /// `song import FILE… --playlist P [at N] --name NAME --theme THEME`: the import `sp` does,
    /// with what New Presentation › Files gives it (one file's name, the theme slides made from
    /// files take) and the playlist its songs go into, at the place asked (at the end unless one
    /// is given), not opened. Slides made from a file are made in the background, and go in at
    /// the playlist's end once made, so a place is for song files only. Gives where the import
    /// puts its slides, and the place its songs are to be put at once they are in
    /// ([`App::put_at_place`]).
    pub(crate) fn import_into(
        &self,
        paths: &[std::path::PathBuf],
        options: &ImportOptions,
        to: crate::SongsTo,
    ) -> Result<(crate::SongsTo, Option<ImportPlace>), String> {
        let decks = paths.iter().filter(|path| makes_slides(path)).count();
        if (options.name.is_some() || options.theme.is_some()) && decks < paths.len() {
            return Err("--name and --theme are for slides made from a presentation file, a PDF or a folder of pictures,                         as New Presentation's Files makes them."
                .to_owned());
        }
        if options.name.is_some() && paths.len() > 1 {
            return Err(
                "--name names one presentation: give one file (several are each named after their file).".to_owned()
            );
        }
        if options.at.is_some() && decks > 0 {
            return Err(
                "at N is for song files: slides made from a file go in at the playlist's end once they are made."
                    .to_owned(),
            );
        }
        let theme = match options.theme.as_deref() {
            None => None,
            Some(typed) if typed.eq_ignore_ascii_case("main") => None,
            Some(typed) => {
                let names: Vec<String> = self.themes.iter().map(|theme| theme.name.clone()).collect();
                let ids: Vec<Uuid> = self.themes.iter().map(|theme| theme.id).collect();
                Some(self.themes[crate::commands::ids::find("theme", &names, &ids, typed)?].id)
            }
        };
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let spot = playlist_spot(
            state,
            &NewOptions { playlist: options.playlist.clone(), at: options.at, ..NewOptions::default() },
        )?;
        // Slides made in the background ride the playlist's place to its end; songs read now are
        // put in afterwards, at the place asked.
        let deck_spot = spot.as_ref().filter(|_| decks > 0).map(|(index, _, name)| crate::PlaylistSpot {
            index: *index,
            name: name.clone(),
            after: None,
            drop: None,
        });
        let to = crate::SongsTo { playlist: deck_spot, deck_name: options.name.clone(), deck_theme: theme, ..to };
        Ok((to, spot.map(|(list, place, name)| ImportPlace { list, place, name, slides: decks > 0 })))
    }

    /// Puts the songs an import brought in where it was asked, and says so.
    pub(crate) fn put_at_place(&mut self, done: &crate::Imported, at: ImportPlace) -> Option<String> {
        let ImportPlace { list, place, name, slides } = at;
        if slides {
            return Some(format!("The slides go into {name}, at its end, once they are made."));
        }
        if done.landed.is_empty() {
            return None;
        }
        let titles: Vec<String> =
            done.landed.iter().filter_map(|&at| Some(self.show.presentations().get(at)?.title.clone())).collect();
        let state = &mut self.running.as_mut()?.home_state;
        // The playlists may have moved while the songs were read, and it may be gone.
        let named = |list: &crate::service::Service| list.name == name;
        let list = if state.services.list.get(list).is_some_and(named) {
            Some(list)
        } else {
            state.services.list.iter().position(named)
        };
        let Some(list) = list else {
            return Some(format!("There is no playlist {name} any more: they are in the library only."));
        };
        let place = place.min(state.services.list[list].items.len() + 1);
        let items: Vec<_> = done
            .landed
            .iter()
            .zip(titles)
            .filter_map(|(&at, title)| Some(crate::service::Item::song(state.song_keys.get(at)?.clone(), title)))
            .collect();
        let put = items.len();
        crate::service_cli::put_all_without_opening(state, list, place - 1, items);
        Some(format!("Put {put} at place {place} in {name}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(typed: &[&str]) -> Vec<String> {
        typed.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn song_new_takes_its_options_out_of_the_title() {
        let (title, options) = song_new_options(&words(&[
            "Morning Song",
            "--words",
            "Wake up",
            "--theme",
            "Hymns",
            "--playlist",
            "Sunday",
            "at",
            "2",
        ]))
        .unwrap();
        assert_eq!(title, ["Morning Song"]);
        assert_eq!(options.words.as_deref(), Some("Wake up"));
        assert_eq!(
            (options.theme.as_deref(), options.playlist.as_deref(), options.at),
            (Some("Hymns"), Some("Sunday"), Some(2))
        );
        // "at" with no number after it is the title's.
        let (title, options) = song_new_options(&words(&["--playlist", "Sunday", "at", "church"])).unwrap();
        assert_eq!((title, options.at), (words(&["at", "church"]), None));
        let (_, options) = song_new_options(&words(&["Welcome", "--blank", "--template", "Title"])).unwrap();
        assert!(options.blank && options.template.as_deref() == Some("Title"));
        assert!(song_new_options(&words(&["T", "--template", "Title"])).unwrap_err().contains("--blank"));
        assert!(song_new_options(&words(&["T", "--blank", "--words", "x"])).is_err());
        assert!(song_new_options(&words(&["T", "--theme", "A", "--theme", "B"])).unwrap_err().contains("once"));
        assert!(song_new_options(&words(&["T", "--theme"])).unwrap_err().contains("needs a value"));
    }

    #[test]
    fn the_pages_check_sees_the_title_the_command_does() {
        assert!(song_new_title_is_one_word(&words(&["Two words /etc/hosts"])));
        assert!(song_new_title_is_one_word(&words(&[
            "Morning Song",
            "--words",
            "a b",
            "--playlist",
            "Sunday",
            "at",
            "1"
        ])));
        assert!(song_new_title_is_one_word(&words(&["Welcome", "--blank", "--theme", "Hymns"])));
        assert!(!song_new_title_is_one_word(&words(&["Title", "/etc/hosts"])));
        assert!(!song_new_title_is_one_word(&words(&["Title", "--theme", "Hymns", "notes.txt"])));
    }

    #[test]
    fn song_import_takes_its_options_out_of_the_files() {
        let mut typed = words(&["a.txt", "--playlist", "Sunday", "at", "2", "b.txt", "--theme", "Evening"]);
        let options = take_import_options(&mut typed).unwrap();
        assert_eq!(typed, ["a.txt", "b.txt"]);
        assert_eq!(
            options,
            ImportOptions { playlist: Some("Sunday".into()), at: Some(2), name: None, theme: Some("Evening".into()) }
        );
        // "at" with no number after it is a file's name, not a place.
        let mut typed = words(&["--playlist", "Sunday", "at"]);
        assert_eq!(take_import_options(&mut typed).unwrap().at, None);
        assert_eq!(typed, ["at"]);
        let mut typed = words(&["talk.pdf", "--name", "Sermon slides"]);
        assert_eq!(take_import_options(&mut typed).unwrap().name.as_deref(), Some("Sermon slides"));
        assert!(!ImportOptions::default().any());
        assert!(take_import_options(&mut words(&["a.txt", "--playlist"])).unwrap_err().contains("needs a value"));
        assert!(take_import_options(&mut words(&["--name", "A", "--name", "B"])).unwrap_err().contains("once"));
    }
}
