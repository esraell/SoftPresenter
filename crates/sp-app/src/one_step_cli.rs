//! Making things in one step, as the window's sheets do: `song new` with its theme, a blank
//! slide's template and a place in a playlist (New Presentation), read here once for the
//! command and for the remote page's check, so both see the same title.

use sp_model::Uuid;

use crate::commands::ids::find as find_by_id;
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

impl crate::App {
    /// `song words SONG TEXT`: a song's words replaced by song text given in the request (one
    /// word, quoted, line breaks and all), as Edit Words' Done replaces them: its slides made
    /// again from the text, keeping their look, the chorus sung after each verse, one step to
    /// undo. For a page or a script that has the words but no file at the computer.
    pub(crate) fn song_words(&mut self, words: &[String]) -> Result<crate::control::Reply, String> {
        let usage = "song words SONG TEXT";
        let [song, text] = words else { return Err(usage.to_owned()) };
        if text.len() > LONGEST_WORDS {
            return Err(format!(
                "Those words are {} KB; a song's words given in a command are {} KB at most.",
                text.len().div_ceil(1024),
                LONGEST_WORDS / 1024
            ));
        }
        let at = self.find_song(song)?;
        let presentation = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
        let mut changed = presentation.reflowed(&sp_model::decode_html_references(text));
        changed.follow_parts_as_text(&crate::home::chorus_after_name());
        if changed.slide_count() == 0 {
            return Err(format!("Those words have no slides in them; {} is unchanged.", presentation.title));
        }
        let count = changed.slide_count();
        self.change_song(at, changed);
        Ok(crate::control::Reply::done(format!("{} now has the words given: {count} slides.", presentation.title)))
    }

    /// The theme (`None`: the main one) and blank slide's template a new song is made with, as
    /// New Presentation's pickers give them: the template one of that theme's slide templates.
    pub(crate) fn new_song_look(&self, options: &NewOptions) -> Result<(Option<Uuid>, Option<Uuid>), String> {
        let theme = match options.theme.as_deref() {
            None => None,
            Some(typed) if typed.eq_ignore_ascii_case("main") => None,
            Some(typed) => {
                let names: Vec<String> = self.themes.iter().map(|theme| theme.name.clone()).collect();
                let ids: Vec<Uuid> = self.themes.iter().map(|theme| theme.id).collect();
                Some(find_by_id("theme", &names, &ids, typed)?)
            }
        };
        let template = match options.template.as_deref() {
            None => None,
            Some(typed) => {
                let look = theme.and_then(|at| self.themes.get(at)).unwrap_or(&self.theme);
                let templates: Vec<_> = look.slide_templates().collect();
                let names: Vec<String> = templates.iter().map(|template| template.name.clone()).collect();
                let ids: Vec<Uuid> = templates.iter().map(|template| template.id).collect();
                let at = find_by_id("template", &names, &ids, typed)
                    .map_err(|problem| format!("{problem} The theme {} has: {}.", look.name, names.join(", ")))?;
                Some(templates[at].id)
            }
        };
        Ok((theme.map(|at| self.themes[at].id), template))
    }

    /// Where `--playlist P [at N]` puts a new song: the playlist's place among the playlists, the
    /// place in it (at its end unless one is given), and its name. Asked before the song is
    /// made, so a place that isn't there makes nothing.
    pub(crate) fn new_song_spot(&self, options: &NewOptions) -> Result<Option<(usize, usize, String)>, String> {
        let Some(typed) = options.playlist.as_deref() else { return Ok(None) };
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let names: Vec<String> = state.services.list.iter().map(|playlist| playlist.name.clone()).collect();
        let list = find("playlist", &names, typed)?;
        let count = state.services.list[list].items.len();
        let place = options.at.unwrap_or(count + 1);
        if !(1..=count + 1).contains(&place) {
            return Err(format!("{} has {count} items; a song can go at 1 to {}.", names[list], count + 1));
        }
        Ok(Some((list, place, names[list].clone())))
    }

    /// Puts the song made at `song` (its place in the show) into the playlist at the place
    /// [`App::new_song_spot`] found, as a drop between two rows does, without opening it; what
    /// it says of it.
    pub(crate) fn put_new_song(&mut self, song: usize, (list, place, name): (usize, usize, String)) -> Option<String> {
        let title = self.show.presentations().get(song)?.title.clone();
        let state = &mut self.running.as_mut()?.home_state;
        let key = state.song_keys.get(song)?.clone();
        crate::service_cli::put_without_opening(state, list, place - 1, crate::service::Item::song(key, title));
        Some(format!("Put it at place {place} in {name}."))
    }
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

impl crate::App {
    /// `song import FILE… --playlist P [at N] --name NAME --theme THEME`: the import `sp` does,
    /// with what New Presentation › Files gives it (one file's name, the theme slides made from
    /// files take) and the playlist its songs go into, at the place asked (at the end unless one
    /// is given), not opened. Slides made from a file are made in the background, and go in at
    /// the playlist's end once made, so a place is for song files only.
    pub(crate) fn import_into(
        &mut self,
        paths: &[std::path::PathBuf],
        options: &ImportOptions,
        to: crate::SongsTo,
    ) -> Result<(crate::Imported, Option<String>), String> {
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
                Some(self.themes[find_by_id("theme", &names, &ids, typed)?].id)
            }
        };
        let spot = self.new_song_spot(&NewOptions {
            playlist: options.playlist.clone(),
            at: options.at,
            ..NewOptions::default()
        })?;
        // Slides made in the background ride the playlist's place to its end; songs read now are
        // put in afterwards, at the place asked.
        let deck_spot = spot.as_ref().filter(|_| decks > 0).map(|(index, _, name)| crate::PlaylistSpot {
            index: *index,
            name: name.clone(),
            after: None,
            drop: None,
        });
        let to = crate::SongsTo { playlist: deck_spot, deck_name: options.name.clone(), deck_theme: theme, ..to };
        let done = self.import_songs_to(paths, &to);
        let said = match spot {
            Some((list, place, name)) if decks == 0 && !done.landed.is_empty() => {
                let titles: Vec<String> = done
                    .landed
                    .iter()
                    .filter_map(|&at| Some(self.show.presentations().get(at)?.title.clone()))
                    .collect();
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                let mut put = 0;
                for (&at, title) in done.landed.iter().zip(titles) {
                    let Some(key) = state.song_keys.get(at).cloned() else { continue };
                    let item = crate::service::Item::song(key, title);
                    crate::service_cli::put_without_opening(state, list, place - 1 + put, item);
                    put += 1;
                }
                Some(format!("Put {put} at place {place} in {name}."))
            }
            Some((_, _, name)) if decks > 0 => {
                Some(format!("The slides go into {name}, at its end, once they are made."))
            }
            _ => None,
        };
        Ok((done, said))
    }
}

/// `words … to MORE` split at the last `to`: what comes before it, and the words after it.
fn split_at_to(words: &[String]) -> Option<(String, String)> {
    let at = words.iter().rposition(|w| w.eq_ignore_ascii_case("to"))?;
    let (before, after) = (words[..at].join(" "), words[at + 1..].join(" "));
    (!before.trim().is_empty() && !after.trim().is_empty()).then_some((before, after))
}

impl crate::App {
    /// `audio playlist use NAME` (the playlist the Audio tab shows, where Add puts tracks, as its
    /// Playlist choice) and `audio playlist rename NAME to NEW` (its Rename); `None` for another
    /// word.
    pub(crate) fn audio_playlist_more(&mut self, words: &[String]) -> Option<Result<crate::control::Reply, String>> {
        let word = words.first()?.to_lowercase();
        if !matches!(word.as_str(), "use" | "rename") {
            return None;
        }
        Some(self.audio_playlist_use_or_rename(&word, &words[1..]))
    }

    fn audio_playlist_use_or_rename(&mut self, word: &str, words: &[String]) -> Result<crate::control::Reply, String> {
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let names: Vec<String> = state.audio.playlists.iter().map(|playlist| playlist.name.clone()).collect();
        let ids: Vec<Uuid> = state.audio.playlists.iter().map(|playlist| playlist.id).collect();
        if word == "use" {
            let at = find_by_id("audio playlist", &names, &ids, &words.join(" "))?;
            state.audio.current = at;
            state.audio_changed = true;
            return Ok(crate::control::Reply::done(format!(
                "The Audio tab shows {}; Add puts tracks there.",
                names[at]
            )));
        }
        let (typed, new) = split_at_to(words).ok_or("audio playlist rename NAME to NEW")?;
        let at = find_by_id("audio playlist", &names, &ids, &typed)?;
        let new = new.trim().to_owned();
        if names.iter().enumerate().any(|(other, name)| other != at && name.eq_ignore_ascii_case(&new)) {
            return Err(format!("There is an audio playlist called {new} already."));
        }
        state.audio.playlists[at].name = new.clone();
        state.audio_changed = true;
        Ok(crate::control::Reply::done(format!("Renamed the audio playlist {} to {new}.", names[at])))
    }

    /// `audio track move TRACK to N`, `audio track rename TRACK to NAME` and `audio track remove
    /// TRACK`: a track of the playlist the Audio tab shows, dragged to another place, renamed, or
    /// taken out (the sound file stays; one playing plays on), as its rows do.
    pub(crate) fn audio_track(&mut self, words: &[String]) -> Result<crate::control::Reply, String> {
        let usage = "audio track move TRACK to N | audio track rename TRACK to NAME | audio track remove TRACK";
        let word = words.first().map(|w| w.to_lowercase()).unwrap_or_default();
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let shown = state.audio.shown();
        let (list, names): (String, Vec<String>) =
            (shown.name.clone(), shown.tracks.iter().map(|track| track.name.clone()).collect());
        let ids: Vec<Uuid> = shown.tracks.iter().map(|track| track.id).collect();
        let found = |typed: &str| {
            find_by_id("track", &names, &ids, typed).map_err(|problem| format!("{problem} The Audio tab shows {list}."))
        };
        match word.as_str() {
            "move" => {
                let (typed, to) = split_at_to(&words[1..]).ok_or(usage)?;
                let from = found(&typed)?;
                let place = to.trim().parse::<usize>().ok().filter(|place| (1..=names.len()).contains(place));
                let place = place.ok_or_else(|| {
                    format!("{list} has {} tracks; a track can go at 1 to {}.", names.len(), names.len())
                })?;
                let tracks = &mut state.audio.shown_mut().tracks;
                let moved = tracks.remove(from);
                tracks.insert(place - 1, moved);
                state.audio_changed = true;
                Ok(crate::control::Reply::done(format!("Moved {} to place {place} in {list}.", names[from])))
            }
            "rename" => {
                let (typed, new) = split_at_to(&words[1..]).ok_or(usage)?;
                let at = found(&typed)?;
                let new = new.trim().to_owned();
                state.audio.shown_mut().tracks[at].name = new.clone();
                state.audio_changed = true;
                Ok(crate::control::Reply::done(format!("Renamed {} to {new} in {list}.", names[at])))
            }
            "remove" => {
                let at = found(&words[1..].join(" "))?;
                let id = state.audio.shown().tracks[at].id;
                state.audio_request = Some(crate::home::AudioRequest::Remove(id));
                self.handle_audio();
                Ok(crate::control::Reply::done(format!("Took {} out of {list}; the sound file stays.", names[at])))
            }
            _ => Err(usage.to_owned()),
        }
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
