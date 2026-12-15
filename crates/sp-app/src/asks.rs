//! Confirmation words for Remote Control commands, using the window's questions and buttons.

use crate::App;
use crate::control::{find, find_media};
use crate::home::cant_undo;
use crate::i18n::{quoted, t, tf};

pub struct Ask {
    pub question: String,
    pub yes: String,
}

/// The command as the song handler will see it after taking out any library options.
fn command_words(args: &[String]) -> Vec<&str> {
    let song = args.first().is_some_and(|word| word.eq_ignore_ascii_case("song"));
    let mut args = args.iter();
    let mut words = Vec::new();
    while let Some(word) = args.next() {
        if song && word == "--library" {
            let _ = args.next();
        } else {
            words.push(word.as_str());
        }
    }
    words
}

pub(crate) fn confirmed(args: &[String]) -> bool {
    command_words(args).get(2..).is_some_and(|words| words.contains(&"--yes"))
}

/// These commands answer the window's question but their local handlers take no confirmation flag.
pub(crate) fn window_only(args: &[String]) -> bool {
    let words = command_words(args);
    let [command, action, rest @ ..] = words.as_slice() else { return false };
    command.eq_ignore_ascii_case("song")
        && (action.eq_ignore_ascii_case("keep") || (action.eq_ignore_ascii_case("reload") && rest.contains(&"--now")))
}

/// Keep a library's name even if it happens to spell the confirmation flag.
pub(crate) fn strip_page_yes(args: &mut Vec<String>) {
    let mut library_value = false;
    args.retain(|word| {
        let keep = library_value || word != "--yes";
        library_value = !library_value && word == "--library";
        keep
    });
}

/// Looks at the app's current names without reloading or changing anything.
pub fn window_asks(app: &App, args: &[String]) -> Option<Ask> {
    question(Some(app), args)
}

fn question(app: Option<&App>, args: &[String]) -> Option<Ask> {
    let words = command_words(args);
    let [command, action, rest @ ..] = words.as_slice() else { return None };
    let command = command.to_ascii_lowercase();
    let action = action.to_ascii_lowercase();
    let typed = rest.iter().copied().filter(|word| *word != "--yes").collect::<Vec<_>>().join(" ");
    let state = app.and_then(|app| app.running.as_ref()).map(|running| &running.home_state);
    let delete = || t("dialogs.delete", "Delete");
    let remove = || t("screens.remove", "Remove");

    let (title, note, yes) = match (command.as_str(), action.as_str()) {
        ("song", "delete") => {
            let at = app.and_then(|app| app.find_song_as_is(&typed).ok());
            let song = app.and_then(|app| app.show.presentations().get(at?));
            let title = quoted(song.map_or(typed.as_str(), |song| &song.title));
            let note = t(
                "dialogs.delete_song.note",
                "A presentation made in SoftPresenter goes to the Trash. One opened from elsewhere stays where it is on your Mac.",
            );
            let live = app.and_then(|app| app.show.live()).is_some_and(|live| Some(live.presentation) == at);
            let note = if live {
                let on_screen = t("dialogs.delete_song.live", "It\u{2019}s on the screens now; it comes off.");
                format!("{on_screen} {note}")
            } else {
                note.to_owned()
            };
            (tf("dialogs.delete_song", "Delete {title}?", &[("title", &title)]), cant_undo(&note), delete())
        }
        ("media", "delete") => {
            let name = app.and_then(|app| {
                let bin = app.show.media();
                find_media(bin, &typed).ok().map(|at| bin[at].name.as_str())
            });
            let name = quoted(name.unwrap_or(&typed));
            (
                tf("dialogs.delete_media", "Delete {name} from the media bin?", &[("name", &name)]),
                cant_undo(t("dialogs.delete_media.note", "The file stays where it is on your Mac.")),
                delete(),
            )
        }
        ("media-playlist", "delete") => {
            let names: Vec<String> =
                state.into_iter().flat_map(|state| &state.media_playlists).map(|list| list.name.clone()).collect();
            let name = quoted(find("media playlist", &names, &typed).map_or(typed.as_str(), |at| &names[at]));
            let note = t("media.delete_playlist.hint", "The media stays in All Media");
            (
                tf("dialogs.delete_media_playlist", "Delete the media playlist {name}?", &[("name", &name)]),
                cant_undo(&format!("{note}.")),
                t("mediarow.delete", "Delete"),
            )
        }
        ("screen", "delete") => {
            let names: Vec<String> =
                state.into_iter().flat_map(|state| &state.screens).map(|screen| screen.name.clone()).collect();
            let name = quoted(find("screen", &names, &typed).map_or(typed.as_str(), |at| &names[at]));
            (
                tf("screens.remove.question", "Remove the screen {name}?", &[("name", &name)]),
                cant_undo(t("screens.remove.note", "Nothing more is sent to it, and its settings go.")),
                remove(),
            )
        }
        ("theme", "delete") => {
            let themes = app.map_or(&[][..], |app| app.themes.as_slice());
            let names: Vec<String> = themes.iter().map(|theme| theme.name.clone()).collect();
            let at = find("theme", &names, &typed).ok();
            let name = at.map_or_else(|| typed.as_str().into(), |at| crate::theme_store::shown_theme_name(&themes[at]));
            let note = if app.is_some_and(|app| Some(app.songs_theme) == at) {
                t(
                    "dialogs.delete_theme.main",
                    "It is the main theme: presentations and Bible slides will use the built-in theme instead.",
                )
            } else {
                ""
            };
            (tf("dialogs.delete_theme", "Delete the theme \"{name}\"?", &[("name", &name)]), cant_undo(note), delete())
        }
        ("bible", "remove") => {
            let bibles = state.map_or(&[][..], |state| state.bible.shelf.bibles.as_slice());
            let names: Vec<String> = bibles.iter().map(|bible| bible.name.clone()).collect();
            let at = bibles
                .iter()
                .position(|bible| bible.short.eq_ignore_ascii_case(&typed))
                .or_else(|| find("Bible", &names, &typed).ok());
            let name = quoted(at.map_or(typed.as_str(), |at| &names[at]));
            (
                tf("dialogs.remove_bible", "Remove the Bible {name}?", &[("name", &name)]),
                t("dialogs.remove_bible.note", "Its file goes to the Trash.").to_owned(),
                t("bibles.window.remove", "Remove"),
            )
        }
        ("catalog", "remove") => {
            let name = crate::catalog::songbook(&typed).map_or(typed.as_str(), |book| book.name());
            (
                tf("integrations.songbooks.remove_title", "Remove the {name} songbook?", &[("name", name)]),
                t(
                    "integrations.songbooks.remove_note",
                    "Its songs leave this computer. Songs already in your library stay, and the songbook can be downloaded again.",
                )
                .to_owned(),
                t("integrations.songbooks.remove", "Remove"),
            )
        }
        ("songbook", "remove") => {
            let name = crate::free_songbooks::find(&typed).map_or(typed.as_str(), |book| book.name);
            (
                tf("freesongbooks.remove_title", "Remove {name}?", &[("name", name)]),
                t(
                    "freesongbooks.remove_note",
                    "Its songs leave your library and go to the Trash, except songs you have changed and songs a playlist or another library uses, which stay as yours. It can be installed again.",
                )
                .to_owned(),
                t("freesongbooks.remove", "Remove"),
            )
        }
        ("voxlive", "disconnect") => (
            t("integrations.voxlive.disconnect.question", "Disconnect VoxLive?").to_owned(),
            cant_undo(t(
                "integrations.voxlive.disconnect.note",
                "The key is forgotten on this computer; it stays in VoxLive until you revoke it there.",
            )),
            t("integrations.disconnect", "Disconnect"),
        ),
        ("canva", "disconnect") => (
            t("integrations.canva.disconnect.question", "Disconnect Canva Sync?").to_owned(),
            cant_undo(t(
                "integrations.canva.disconnect.note",
                "The sign-in is forgotten on this computer; it stays in Canva until you take it back there.",
            )),
            t("integrations.disconnect", "Disconnect"),
        ),
        ("timelychurch", "disconnect") => (
            t("integrations.timelychurch.disconnect.question", "Disconnect TimelyChurch?").to_owned(),
            cant_undo(t(
                "integrations.timelychurch.disconnect.note",
                "This computer stops following TimelyChurch and forgets its connection. The songs and playlists it made stay as they are.",
            )),
            t("integrations.disconnect", "Disconnect"),
        ),
        ("song", "reload" | "keep") if action == "keep" || rest.contains(&"--now") => {
            let typed = if action == "reload" {
                rest.iter().copied().filter(|word| !matches!(*word, "--now" | "--yes")).collect::<Vec<_>>().join(" ")
            } else {
                typed
            };
            let app = app?;
            let at = app.find_song_as_is(&typed).ok()?;
            let name = quoted(&app.show.presentations().get(at)?.title);
            let yes = if action == "reload" {
                t("notices.ask.reload", "Reload")
            } else {
                t("notices.ask.keep_mine", "Keep mine")
            };
            (
                tf(
                    "notices.ask.changed_outside",
                    "{name} was changed outside SoftPresenter. Read it again from its file, or keep SoftPresenter's version and write it over the file?",
                    &[("name", &name)],
                ),
                String::new(),
                yes,
            )
        }
        _ => return None,
    };
    let question = if note.is_empty() { title } else { format!("{title} {note}") };
    Some(Ask { question, yes: yes.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_cover_every_command_that_needs_yes() {
        // The app commands documented with a required --yes in docs/cli.md.
        const NEEDS_YES: &[&str] = &[
            "media delete COUNTDOWN",
            "media-playlist delete LOOP",
            "bible remove KJV",
            "song delete AMAZING",
            "catalog remove en",
            "songbook remove pv3300",
            "theme delete EVENING",
            "screen delete STAGE",
            "voxlive disconnect",
            "canva disconnect",
            "timelychurch disconnect",
        ];
        for command in NEEDS_YES {
            let args = command.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
            // The same question builder as window_asks, with the typed names in place of
            // names resolved from a running app.
            let ask = question(None, &args).unwrap_or_else(|| panic!("{command} needs a question"));
            assert!(!ask.question.is_empty() && !ask.yes.is_empty(), "{command}");
            assert!(!window_only(&args), "{command} needs to keep --yes for sp");
        }
    }
}
