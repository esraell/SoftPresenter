//! The Theme Editor's Real song: a slide of a song from the library on the canvas, drawn by the
//! function the audience screens draw with.
//!
//! A template's boxes say only the sample words while it is edited, so a box no words go in
//! looks like any other. With Real song on, the canvas shows a slide of a song as a screen with
//! this theme shows it ([`crate::output::drawn_slide`], in the version whose templates are
//! open): words the template has no box for are missing there as they would be on the screen.
//! The screens choose the template for a slide themselves ([`sp_model::Theme::template_for`],
//! [`sp_model::Theme::version_template_for`]); the preview never forces one. It shows a slide
//! of the song that the open template draws, and when the song has none, says which template
//! draws the song instead.

use std::sync::Arc;

use sp_engine::Show;
use sp_model::{Presentation, Role, Slide, Theme, ThemeTemplate, Uuid};

use crate::home::HomeState;

/// Whether Real song is on, and the song chosen for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemePreview {
    pub on: bool,
    /// The song chosen from the menu, by the name it is found by ([`HomeState::song_keys`]).
    /// With none chosen (or one that has gone): the song open, or the first with a translation.
    pub song: Option<String>,
}

/// What the preview finds for the template open.
#[derive(Clone, Debug, PartialEq)]
pub enum Found<'a> {
    /// A slide of the song that the screens draw with the open template.
    Slide(&'a Slide),
    /// No slide of the song is drawn with the open template: the template that draws its first.
    Elsewhere(Option<&'a ThemeTemplate>),
}

/// The template a screen with `theme` draws a slide with while `version` is on: the version's
/// for the slide's kind when the theme has one, or else the usual one, as
/// [`crate::output::drawn_slide`] has it.
pub fn screen_template<'a>(theme: &'a Theme, version: Option<Uuid>, slide: &Slide) -> Option<&'a ThemeTemplate> {
    version.and_then(|version| theme.version_template_for(slide, version)).or_else(|| theme.template_for(slide))
}

/// Whether a slide carries a song's words in its second language.
fn translated(slide: &Slide) -> bool {
    slide.objects.iter().any(|object| object.role.as_ref() == Some(&Role::translation()) && object.holds_song_words())
}

/// The slide of `song` shown for the template `open`: its first that the screens draw with
/// that template, one with a translation if it has one.
pub fn find<'a>(theme: &'a Theme, version: Option<Uuid>, open: Uuid, song: &'a Presentation) -> Found<'a> {
    let drawn_here = |slide: &&Slide| screen_template(theme, version, slide).is_some_and(|with| with.id == open);
    let slides = || song.slides().map(|(_, slide)| slide).filter(drawn_here);
    match slides().find(|slide| translated(slide)).or_else(|| slides().next()) {
        Some(slide) => Found::Slide(slide),
        None => Found::Elsewhere(song.slides().next().and_then(|(_, slide)| screen_template(theme, version, slide))),
    }
}

/// A slide as an audience screen with `theme` draws it while `version` is on: the screens' own
/// function, with every build played and nothing hidden. Words the version's template has no
/// box for are not on it.
pub fn drawn(slide: &Slide, theme: &Theme, version: Option<Uuid>, title: Option<&str>) -> Arc<Slide> {
    let values = crate::links::Values { title, ..Default::default() };
    let clock = sp_model::BuildClock::settled(slide.click_steps().len());
    crate::output::drawn_slide(slide, theme, version, clock, &values, false, None)
}

/// The song the preview shows, by its place among the songs: the one chosen, or else the song
/// open when it has slides, or else the first with a translation, or the first with slides.
pub fn song(state: &HomeState, show: &Show) -> Option<usize> {
    if !state.theme_preview.on {
        return None;
    }
    let songs = show.presentations();
    // A song of the library, as the song menu lists them: not the Bible page's passage, the
    // catalog's or VoxLive's item, nor a song taken out.
    let hidden = state.hidden_slots();
    let usable = |at: &usize| {
        !hidden.contains(at)
            && !state.removed_songs.contains(at)
            && state.song_keys.get(*at).is_some()
            && songs.get(*at).is_some_and(|song| song.slides().next().is_some())
    };
    let chosen = state.theme_preview.song.as_ref().and_then(|key| state.song_keys.iter().position(|have| have == key));
    chosen
        .filter(usable)
        .or_else(|| Some(show.selected()).filter(usable))
        .or_else(|| (0..songs.len()).filter(usable).find(|&at| songs[at].slides().any(|(_, slide)| translated(slide))))
        .or_else(|| (0..songs.len()).find(usable))
}

/// What the canvas shows instead of the template's sample words: the preview's slide as the
/// screens draw it, when Real song is on, a song template is open and the song has a slide it
/// draws. `theme` is the theme the editor has open, as the app has taken it.
pub fn canvas_slide(state: &HomeState, show: &Show, theme: &Theme) -> Option<Arc<Slide>> {
    let edit = state.theme_edit.as_ref().filter(|_| state.theme_preview.on)?;
    let open = edit.open_template().filter(|open| open.songs)?;
    let song = show.presentations().get(song(state, show)?)?;
    match find(theme, edit.version, open.id, song) {
        Found::Slide(slide) => Some(drawn(slide, theme, edit.version, Some(&song.title))),
        Found::Elsewhere(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use sp_model::{BIBLE_TEMPLATE, BoxStyle, Version, parse_song_text};

    use super::*;
    use crate::home::ThemeEdit;

    fn roles(slide: &Slide) -> Vec<&str> {
        slide.objects.iter().filter_map(|object| object.role.as_ref()).map(|role| role.0.as_str()).collect()
    }

    fn two_languages() -> Presentation {
        parse_song_text(
            "Light",
            "[Verse 1]\nLight rises\n--\nSvitlo skhodyt\n\n[Verse 2]\nDay breaks\n--\nDen nastaye\n",
        )
    }

    /// The built-in theme with a version whose Two languages has, in place of its Main box, a
    /// box with a role made from its name, `main`: the church's theme as it was in memory,
    /// before a theme read from a file was mended.
    fn church() -> (Theme, Uuid) {
        let mut theme = Theme::builtin();
        let concert = Version { id: Uuid::from_u128(0xc0), name: "Concert".to_owned() };
        assert!(theme.add_version(&concert, &[0, 1]));
        let boxes = &mut theme.versions[0].templates[0].boxes;
        let main = boxes.iter().position(|style| style.role == Role::primary()).expect("the Main box");
        let named_main = BoxStyle { role: Role("main".to_owned()), ..boxes.remove(main) };
        boxes.push(named_main);
        (theme, concert.id)
    }

    #[test]
    fn the_previews_slide_is_what_the_screens_draw_for_that_slide_and_version() {
        let (theme, concert) = church();
        let song = two_languages();
        let open = theme.versions[0].templates[0].id;
        let Found::Slide(slide) = find(&theme, Some(concert), open, &song) else { panic!("a slide of the song") };
        assert_eq!(roles(slide), ["primary", "translation"], "the song's slide has both languages");
        // The preview's slide is the screens' own, by the screens' own function: the same
        // slide, and no main words, which the version's template has no box for.
        let preview = drawn(slide, &theme, Some(concert), None);
        let values = crate::links::Values::default();
        let screen = crate::output::drawn_slide(
            slide,
            &theme,
            Some(concert),
            sp_model::BuildClock::settled(0),
            &values,
            false,
            None,
        );
        assert_eq!(*preview, *screen);
        assert_eq!(roles(&preview), ["translation"], "the main words are missing, as on the screen");
        assert_eq!(preview.template, Some(open));
        // With no version on, the usual template draws both.
        let usual = theme.templates[0].id;
        let Found::Slide(slide) = find(&theme, None, usual, &song) else { panic!("a slide of the song") };
        assert_eq!(roles(&drawn(slide, &theme, None, None)), ["primary", "translation"]);
        // Mended (given its Main box back), the version shows both again.
        let mut mended = theme.clone();
        mended.versions[0].templates[0].boxes.last_mut().unwrap().role = Role::primary();
        assert_eq!(roles(&drawn(slide, &mended, Some(concert), None)), ["primary", "translation"]);
    }

    #[test]
    fn the_preview_never_forces_a_template_on_a_song() {
        let (theme, concert) = church();
        let song = two_languages();
        // One language is open, but every slide of this song has two: the screens draw them
        // with Two languages, and the preview says so instead of showing them here.
        let (two, one) = (&theme.templates[0], &theme.templates[1]);
        assert_eq!(find(&theme, None, one.id, &song), Found::Elsewhere(Some(two)));
        // In the version, with the version's templates.
        let version = &theme.versions[0].templates;
        assert_eq!(find(&theme, Some(concert), version[1].id, &song), Found::Elsewhere(Some(&version[0])));
        // A song in one language is drawn with One language; of a song with both kinds of
        // slide, the one with a translation is shown for Two languages.
        let plain = parse_song_text("Plain", "[Verse 1]\nLight rises\n");
        assert!(matches!(find(&theme, None, one.id, &plain), Found::Slide(_)));
        let mixed = parse_song_text("Mixed", "[Verse 1]\nLight rises\n\n[Verse 2]\nDay breaks\n--\nDen nastaye\n");
        let Found::Slide(slide) = find(&theme, None, two.id, &mixed) else { panic!("a slide") };
        assert!(translated(slide));
        // A Bible slide in a song's place is the Bible template's.
        let mut verse = two_languages();
        verse.groups[0].slides[0].template = Some(BIBLE_TEMPLATE);
        let bible = &theme.templates[theme.bible_template_index()];
        assert!(matches!(find(&theme, None, bible.id, &verse), Found::Slide(_)));
    }

    #[test]
    fn real_song_fallback_skips_unavailable_translated_presentations() {
        let show = Show::new(std::iter::repeat_with(|| Arc::new(two_languages())).take(5).collect());
        let mut state = HomeState {
            voxlive_slot: Some(0),
            song_keys: vec!["hidden".to_owned(), "removed".to_owned(), "present".to_owned()],
            ..HomeState::default()
        };
        state.removed_songs.push(1);
        assert_eq!(song(&state, &show), None, "Real song is off");
        state.theme_preview.on = true;
        assert_eq!(song(&state, &show), Some(2));
        state.removed_songs.push(2);
        assert_eq!(song(&state, &show), None, "the rest have no library key");
    }

    #[test]
    fn the_canvas_shows_the_song_only_while_real_song_is_on_and_a_song_template_is_open() {
        let (theme, concert) = church();
        let show = Show::new(vec![Arc::new(parse_song_text("Plain", "[Verse 1]\nOne\n")), Arc::new(two_languages())]);
        let mut edit = ThemeEdit::of(0, theme.clone());
        edit.version = Some(concert);
        let mut state = HomeState {
            theme_edit: Some(edit),
            song_keys: vec!["plain".to_owned(), "light".to_owned()],
            ..HomeState::default()
        };
        assert_eq!(canvas_slide(&state, &show, &theme), None, "off: the template's sample words");
        state.theme_preview.on = true;
        // The song open (the first) has no slide Two languages draws, so none is shown; chosen
        // from the menu, the song in two languages is, without its main words.
        assert_eq!(song(&state, &show), Some(0));
        assert_eq!(canvas_slide(&state, &show, &theme), None);
        state.theme_preview.song = Some("light".to_owned());
        assert_eq!(song(&state, &show), Some(1));
        let shown = canvas_slide(&state, &show, &theme).expect("the song's slide");
        assert_eq!(roles(&shown), ["translation"]);
        // A song that has gone falls back to the one open.
        state.theme_preview.song = Some("gone".to_owned());
        assert_eq!(song(&state, &show), Some(0));
        // What is open but is no song of the library (VoxLive's item, say) is passed over.
        state.voxlive_slot = Some(0);
        assert_eq!(song(&state, &show), Some(1));
        state.voxlive_slot = None;
        // With no song open that has slides, the first with a translation.
        let show = Show::new(vec![Arc::new(parse_song_text("Empty", "")), Arc::new(two_languages())]);
        state.theme_preview.song = None;
        assert_eq!(song(&state, &show), Some(1));
        // A Bible template has no real song.
        let bible = theme.bible_template_index();
        let mut edit = ThemeEdit::of(0, theme.clone());
        edit.template = bible;
        state.theme_edit = Some(edit);
        assert_eq!(canvas_slide(&state, &show, &theme), None);
    }
}
