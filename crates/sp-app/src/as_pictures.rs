//! Pictures of a presentation that came in as slides with something missing: the reader doesn't
//! know every kind of object a presentation file can hold. The notice that says which slides to
//! check then has a key ([`crate::notices::AS_PICTURES`]) that has an app on this computer draw the
//! file, as `song import --as pictures` does.
//!
//! The pictures are a second presentation, right after the slides in the playlist (or in the same
//! library). The slides stay exactly as they are, whoever changed them since and whatever is on
//! the screens, so the key can be pressed at any moment and loses nothing. With something on the
//! screens the new presentation isn't opened by itself: whoever runs the slides keeps them in view.

use std::path::{Path, PathBuf};

use sp_model::Uuid;

use crate::file_import::{Destination, How};
use crate::home::HomeState;
use crate::i18n::{quoted, t, tf, tn};
use crate::notices::Kind;
use crate::service::Item;
use crate::{App, PlaylistSpot, file_name};

/// The words on the notice's key.
pub fn key_words() -> &'static str {
    t("notices.as_pictures.key", "Bring In as Pictures")
}

/// A presentation that came in as slides: its file, and which one it is.
#[derive(Clone, Debug, PartialEq)]
pub struct CameAsSlides {
    pub file: PathBuf,
    pub song: Uuid,
}

/// The title of the pictures, so the two can be told apart in every list.
pub(crate) fn pictures_title(slides: &str) -> String {
    tf("notices.import.as_pictures", "{name} (as pictures)", &[("name", slides)])
}

/// Where the pictures of a presentation go: right after it in a playlist that has it, the one
/// open first; else into a library that has it, the one shown first; else the library alone.
fn beside(state: &HomeState, key: &str) -> Destination {
    let is_it = |item: &Item| matches!(item, Item::Song { key: have, .. } if have == key);
    let front = state.services.front_at();
    let open = state.playlist_open.then_some(front);
    for index in open.into_iter().chain(0..state.services.list.len()) {
        let playlist = &state.services.list[index];
        let chosen =
            state.services.chosen.filter(|at| open == Some(index) && playlist.items.get(*at).is_some_and(is_it));
        if let Some(after) = chosen.or_else(|| playlist.items.iter().position(is_it)) {
            let spot = PlaylistSpot { index, name: playlist.name.clone(), after: Some(after), drop: None };
            return Destination::playlist(state, spot);
        }
    }
    let has = |id: &Uuid| state.libraries.iter().any(|library| library.id == *id && library.has(key));
    let shown = state.library_shown.filter(has);
    let any = || state.libraries.iter().find(|library| library.has(key)).map(|library| library.id);
    shown.or_else(any).map_or(Destination::AllSongs, Destination::Library)
}

/// What the person is told once the pictures are in. `cut`: not all of them came in, said so.
/// `slides_there`: the slides that came in first haven't been deleted meanwhile.
pub(crate) fn done_words(title: &str, count: usize, cut: Option<String>, slides_there: bool) -> String {
    let came = cut.unwrap_or_else(|| {
        tn(
            "notices.as_pictures.done",
            count as u64,
            "{title} came in as {n} picture, just as it looks in the file.",
            "{title} came in as {n} pictures, just as they look in the file.",
            &[("title", &quoted(title))],
        )
    });
    if !slides_there {
        return came;
    }
    format!("{came} {}", t("notices.as_pictures.both", "The slides that came in first are still here, unchanged."))
}

impl App {
    /// Says how a file came in as slides, some of them to check, with the key for pictures.
    pub(crate) fn say_came_as_slides(&mut self, said: String, slides: CameAsSlides) {
        self.offer_pictures(Kind::Info, said, slides);
    }

    pub(crate) fn offer_pictures(&mut self, kind: Kind, said: String, slides: CameAsSlides) {
        if let Some(running) = self.running.as_mut() {
            running.home_state.notices.offer_pictures(kind, said, slides);
            running.home_window.request_redraw();
        }
    }

    /// Where a presentation is among the show's, unless it has been deleted.
    pub(crate) fn place_of_song(&self, song: Uuid) -> Option<usize> {
        let at = self.show.presentations().iter().position(|one| one.id == song)?;
        (!self.removed_songs().contains(&at)).then_some(at)
    }

    /// The key of a notice about slides to check: the file comes in once more, as pictures. The key
    /// goes, so that it is asked for once; the notice that it failed has it again.
    pub(crate) fn bring_in_as_pictures(&mut self, notice: u64) {
        // (Quitting, nothing new is started; the slides are kept as they are.)
        if self.quitting.is_some() {
            return;
        }
        let Some(running) = self.running.as_mut() else { return };
        let Some(slides) = running.home_state.notices.pictures_key_used(notice) else { return };
        let there = self.place_of_song(slides.song);
        let Some(running) = self.running.as_ref() else { return };
        let state = &running.home_state;
        // Deleted meanwhile, its pictures come in all the same: they were asked for.
        let (title, theme, to) = match there {
            Some(at) => {
                let song = &self.show.presentations()[at];
                (song.title.clone(), song.theme, state.song_keys.get(at).map(|key| beside(state, key)))
            }
            None => (file_stem(&slides.file), None, None),
        };
        let to = to.unwrap_or_else(|| Destination::listed(state));
        crate::applog::event(
            "slides",
            &format!("pictures of {} are asked for beside its slides", file_name(&slides.file)),
        );
        self.import_files_as(vec![slides.file.clone()], to, How::pictures_of(slides, pictures_title(&title), theme));
    }
}

fn file_stem(path: &Path) -> String {
    path.file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};
    use crate::libraries::Library;

    fn put(state: &mut HomeState, playlist: usize, keys: &[&str]) {
        let items = keys.iter().map(|key| Item::song((*key).to_owned(), (*key).to_owned())).collect();
        assert!(state.services.put_in(playlist, None, items).is_some());
    }

    /// The pictures go right after the slides, wherever those are by then.
    #[test]
    fn the_pictures_go_right_after_the_slides_in_their_playlist() {
        let mut state = HomeState { playlist_open: true, ..HomeState::default() };
        let front = state.services.front_at();
        put(&mut state, front, &["welcome", "sermon", "closing"]);
        let uid = state.services.front().uids()[1];
        let Destination::Playlist { spot, after } = beside(&state, "sermon") else { panic!("the playlist") };
        assert_eq!((spot.index, spot.after, after), (front, Some(1), Some(uid)));
        // Listed twice, the one open is meant.
        put(&mut state, front, &["sermon"]);
        state.services.chosen = Some(3);
        let Destination::Playlist { spot, .. } = beside(&state, "sermon") else { panic!("the playlist") };
        assert_eq!(spot.after, Some(3));
        // With a library listed, the playlist that has them is found all the same.
        state.playlist_open = false;
        assert!(matches!(beside(&state, "sermon"), Destination::Playlist { .. }));
    }

    /// In no playlist, they go into the library the slides are in, the one shown if it has them.
    #[test]
    fn slides_in_no_playlist_have_their_pictures_in_the_same_library() {
        let mut state = HomeState::default();
        for name in ["Sermons", "Easter"] {
            let mut library = Library::new(name.to_owned());
            library.songs.push("sermon".to_owned());
            state.libraries.push(library);
        }
        let (first, second) = (state.libraries[0].id, state.libraries[1].id);
        assert!(matches!(beside(&state, "sermon"), Destination::Library(id) if id == first));
        state.library_shown = Some(second);
        assert!(matches!(beside(&state, "sermon"), Destination::Library(id) if id == second));
        assert!(matches!(beside(&state, "another"), Destination::AllSongs));
    }

    #[test]
    fn what_is_said_names_the_pictures_and_that_the_slides_are_still_there() {
        with_language(Language::English, || {
            let said = done_words(&pictures_title("Sermon"), 12, None, true);
            assert!(said.contains("Sermon (as pictures)") && said.contains("12 pictures"), "{said}");
            assert!(said.contains("still here, unchanged"), "{said}");
            let cut = done_words("Sermon", 300, Some("The first 300 of 400 came in.".to_owned()), true);
            assert!(cut.starts_with("The first 300") && cut.contains("still here"), "{cut}");
            let deleted = done_words("Sermon", 12, None, false);
            assert!(deleted.contains("12 pictures") && !deleted.contains("still here"), "{deleted}");
        });
    }
}
