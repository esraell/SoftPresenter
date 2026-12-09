//! What a theme's template leaves off the screens drawn with it, for the Theme Editor to say.
//!
//! A screen shows only the words its theme's template has a box for
//! ([`sp_model::ThemeTemplate::shown`]): a third Bible's verse on a screen whose theme has boxes
//! for two, a song's translation on a lower third with a box for the main language alone.
//! Nothing on that screen says so, so the Theme Editor does, with a key that adds the box
//! (`inspector::theme_slide_panel`). What counts as in use is what the slides made now carry:
//! the boxes the Bible page's translations go in, and a song's two languages when a song here
//! has both. A template is asked only about the slides it would be chosen for, by the same
//! choice the screens make ([`sp_model::Theme::template_for`]), so "One language" never says it
//! leaves the translation out while "Two languages" is there to take it. Both the choice and
//! what is left out are [`sp_model::Theme::left_out_of`], the function the screens draw by, so
//! words a template still shows (the main words in a box that took the Main box's place) are
//! never listed.

use sp_engine::Show;
use sp_model::{BIBLE_TEMPLATE, Object, Role, Slide, Theme, ThemeTemplate};

use crate::home::HomeState;

/// Words the open template has no box for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub role: Role,
    /// What the words are called in the window: the name the main theme gave their box
    /// ("Spanish verse"), or their role's in the language set ("Translation").
    pub name: String,
    /// What a box added for them is named: the main theme's name for its box, or the role's
    /// own label, which a template takes as no name of its own (so no translation is saved).
    pub box_name: String,
}

/// What the template open in the Theme Editor leaves off the screens drawn with its theme, in
/// the order the words are in use; nothing when it leaves nothing out, or no template is open.
/// A version's template is not asked: a version is made to leave words off, and says so where
/// it is made.
pub fn of(state: &HomeState, show: &Show) -> Vec<LeftOut> {
    let Some(edit) = state.theme_edit.as_ref().filter(|edit| edit.version.is_none()) else { return Vec::new() };
    let Some(open) = edit.open_template() else { return Vec::new() };
    let page = &state.bible;
    let bible: Vec<Role> = page
        .rows
        .iter()
        .filter(|row| row.bible.is_some())
        .flat_map(|row| [&row.verse, &row.reference])
        .flatten()
        .cloned()
        .collect();
    roles(&edit.theme, open, &bible, || has_translated_song(show)).into_iter().map(|role| named(state, role)).collect()
}

/// The words of `role` as the window names them, and as a box added for them is named.
fn named(state: &HomeState, role: Role) -> LeftOut {
    // A box is called what the main theme, whose boxes the words were made for, calls it.
    let page = &state.bible;
    let given =
        page.boxes.iter().position(|(have, _)| *have == role).and_then(|at| page.box_labels.get(at).cloned().flatten());
    LeftOut {
        name: given.clone().unwrap_or_else(|| crate::editor::role_label(&role)),
        box_name: given.unwrap_or_else(|| role.label()),
        role,
    }
}

/// What the Theme Editor's line under the canvas warns of, for the template open: each is
/// worked out by the functions the screens draw with, never from a box's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// A template for songs with no Main box, whose screens leave a song's main words off: a
    /// version's always (a version shows only words with a box of exactly their role), a usual
    /// one's when no other box is free to take them. `own`: a box of the template's own that is
    /// called as the Main box is ("Main (own box)": a copy of the Main box left in its place by
    /// a theme saved before), by its role and its name, which can be made the Main box.
    NoMain { own: Option<(Role, String)> },
    /// A usual template for songs with no Main box, where the main words still go in another
    /// box (the first of its own): shown here, but left off by a version made from it.
    MainElsewhere { role: Role, name: String },
    /// A version's template that leaves off words the usual template for the same slides shows.
    VersionLeavesOut(Vec<LeftOut>),
}

/// What the line under the canvas warns of for the template open in the Theme Editor: the
/// main words first, then what a version leaves out. `None` when there is nothing to say.
pub fn warning(state: &HomeState) -> Option<Warning> {
    let edit = state.theme_edit.as_ref()?;
    let open = edit.open_template()?;
    Some(match warned(&edit.theme, edit.version, open)? {
        Warned::NoMain => {
            let main = Role::primary();
            let called_main =
                |style: &&sp_model::BoxStyle| crate::editor::word_role_named(&style.role.label()) == Some(main.clone());
            let own = open.boxes.iter().find(called_main).map(|style| (style.role.clone(), named_box(style)));
            Warning::NoMain { own }
        }
        Warned::MainElsewhere(role) => {
            let name = open.style_for(&role).map_or_else(|| role.label(), named_box);
            Warning::MainElsewhere { role, name }
        }
        Warned::VersionLeavesOut(roles) => {
            Warning::VersionLeavesOut(roles.into_iter().map(|role| named(state, role)).collect())
        }
    })
}

/// What a template's box is called in the window: its own name, or its role's.
fn named_box(style: &sp_model::BoxStyle) -> String {
    style.name.clone().unwrap_or_else(|| crate::editor::role_label(&style.role))
}

/// [`Warning`], before the words are named.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Warned {
    NoMain,
    MainElsewhere(Role),
    VersionLeavesOut(Vec<Role>),
}

/// A slide carrying words of these roles, as a song's (or, `bible`, a Bible passage's) does.
fn probe(roles: &[Role], bible: bool) -> Slide {
    let words = roles.iter().map(|role| Object::text(role.clone(), String::new())).collect();
    Slide { template: bible.then_some(BIBLE_TEMPLATE), ..Slide::new(words) }
}

/// What `open`, a usual template of `theme` (`version` none) or one of that version's, is
/// warned of. The slides asked about are a song's in two languages and in one, and a Bible
/// passage's with the words the theme's usual Bible template has boxes for.
fn warned(theme: &Theme, version: Option<sp_model::Uuid>, open: &ThemeTemplate) -> Option<Warned> {
    let has = |slide: &Slide, role: &Role| slide.objects.iter().any(|object| object.role.as_ref() == Some(role));
    let main = Role::primary();
    let songs = [probe(&[main.clone(), Role::translation()], false), probe(std::slice::from_ref(&main), false)];
    if open.songs && !open.bible && open.style_for(&main).is_none() {
        // As a screen drawing a song's slide with this template shows it.
        let shows_main = |slide: &Slide| match version {
            Some(_) => has(&open.in_version(slide), &main),
            None => has(&open.shown(slide), &main) && open.text_style(Some(&main), &Default::default()).is_some(),
        };
        if !songs.iter().all(shows_main) {
            return Some(Warned::NoMain);
        }
        // Shown, in a box that is not theirs.
        return open.text_style(Some(&main), &Default::default()).map(|taken| Warned::MainElsewhere(taken.role));
    }
    let version = version?;
    let usual_bible: Vec<Role> = theme
        .bible_template()
        .map(|template| template.boxes.iter().map(|style| style.role.clone()).collect())
        .unwrap_or_default();
    let mut left_out: Vec<Role> = Vec::new();
    let bible = (!usual_bible.is_empty()).then(|| probe(&usual_bible, true));
    for slide in songs.iter().chain(&bible) {
        // Only the slides the screens would draw with this template of the version.
        if theme.version_template_for(slide, version).map(|template| template.id) != Some(open.id) {
            continue;
        }
        let (usual, here) = (theme.shown(slide), open.in_version(slide));
        for role in usual.objects.iter().filter_map(|object| object.role.as_ref()) {
            if !has(&here, role) && !left_out.contains(role) {
                left_out.push(role.clone());
            }
        }
    }
    (!left_out.is_empty()).then_some(Warned::VersionLeavesOut(left_out))
}

/// Of the roles in use, those the template `open` of `theme` leaves off its screens, each once:
/// of `bible` (the boxes a Bible passage's words go in) when a Bible slide would be drawn with
/// it, and of a song's two languages when a song's slide in both would be and
/// `translated_song` says a song has both (asked only then: it reads every song).
fn roles(theme: &Theme, open: &ThemeTemplate, bible: &[Role], translated_song: impl FnOnce() -> bool) -> Vec<Role> {
    // What a screen leaves off a slide carrying these roles, asked of the theme exactly as the
    // screens ask it (`Theme::left_out_of`, which `Theme::shown` draws by): nothing when the
    // slide would be drawn with another template.
    let left_out_by_open = |roles: &[Role], bible: bool| {
        let words = roles.iter().map(|role| Object::text(role.clone(), String::new())).collect();
        let probe = Slide { template: bible.then_some(BIBLE_TEMPLATE), ..Slide::new(words) };
        match theme.left_out_of(&probe) {
            Some((template, left_out)) if template.id == open.id => left_out,
            _ => Vec::new(),
        }
    };
    let mut left_out = Vec::new();
    if !bible.is_empty() {
        left_out = left_out_by_open(bible, true);
    }
    let of_song = left_out_by_open(&[Role::primary(), Role::translation()], false);
    if !of_song.is_empty() && translated_song() {
        for role in of_song {
            if !left_out.contains(&role) {
                left_out.push(role);
            }
        }
    }
    left_out
}

/// Whether a song in the show has a slide with words in the second language too.
fn has_translated_song(show: &Show) -> bool {
    let translated = |object: &Object| object.role.as_ref() == Some(&Role::translation()) && object.holds_song_words();
    show.presentations().iter().any(|song| {
        song.slides().any(|(_, slide)| slide.template != Some(BIBLE_TEMPLATE) && slide.objects.iter().any(translated))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sp_model::parse_song_text;

    use super::*;
    use crate::home::{BibleRow, ThemeEdit};

    fn role(name: &str) -> Role {
        Role(name.to_owned())
    }

    /// The built-in theme with its template at `at` open, without the boxes of `gone`.
    fn editing(at: usize, gone: &[Role]) -> ThemeEdit {
        let mut theme = Theme::builtin();
        theme.templates[at].boxes.retain(|style| !gone.contains(&style.role));
        let mut edit = ThemeEdit::of(0, theme);
        edit.template = at;
        edit
    }

    /// Rows for Bibles whose words and references go in these boxes.
    fn rows(targets: &[(&str, &str)]) -> Vec<BibleRow> {
        let row = |(verse, reference): &(&str, &str)| BibleRow {
            bible: Some(0),
            verse: Some(role(verse)),
            reference: Some(role(reference)),
        };
        targets.iter().map(row).collect()
    }

    const TWO_BIBLES: [(&str, &str); 2] = [("primary", "reference"), ("translation", "translation-reference")];

    fn translated() -> Show {
        let song = "[Verse 1]\nLight rises\n--\nSvitlo skhodyt\n";
        let show = Show::new(vec![Arc::new(parse_song_text("One", song))]);
        assert!(has_translated_song(&show), "the song is read with its second language");
        show
    }

    fn names(left_out: &[LeftOut]) -> Vec<&str> {
        left_out.iter().map(|words| words.name.as_str()).collect()
    }

    /// The built-in theme with a version, "Offering", whose templates are copies of its two for
    /// songs and its Bible template; returns the version's id.
    fn with_version() -> (Theme, sp_model::Uuid) {
        let mut theme = Theme::builtin();
        let bible = theme.bible_template_index();
        let id = sp_model::Uuid::from_u128(0x0ffe);
        assert!(theme.add_version(&sp_model::Version { id, name: "Offering".to_owned() }, &[0, 1, bible]));
        assert_eq!(theme.set(Some(id)).len(), 3, "the version has its three templates");
        (theme, id)
    }

    #[test]
    fn a_song_template_with_no_main_box_is_warned_of() {
        let main = Role::primary();
        // As it comes, nothing is said of any template, usual or a version's.
        let (theme, offering) = with_version();
        for template in &theme.templates {
            assert_eq!(warned(&theme, None, template), None, "{}", template.name);
        }
        for template in theme.set(Some(offering)) {
            assert_eq!(warned(&theme, Some(offering), template), None, "{}", template.name);
        }
        // Two languages without its Main box: a song in two languages loses its main words
        // (the translation has its box, and no other is free).
        let mut theme = Theme::builtin();
        theme.templates[0].boxes.retain(|style| style.role != main);
        assert_eq!(warned(&theme, None, &theme.templates[0]), Some(Warned::NoMain));
        let song = probe(&[main.clone(), Role::translation()], false);
        assert!(!theme.shown(&song).objects.iter().any(|object| object.role == Some(main.clone())), "as the screens");
        // The church's template: the Main box replaced by a box with a kind of its own. The
        // usual look still puts the main words there, and says where; a version leaves them off.
        let mut own = Theme::builtin().templates[0].boxes[0].clone();
        own.role = role("main");
        own.name = Some("Lyrics".to_owned());
        theme.templates[0].boxes.push(own);
        assert_eq!(warned(&theme, None, &theme.templates[0]), Some(Warned::MainElsewhere(role("main"))));
        assert!(theme.shown(&song).objects.iter().any(|object| object.role == Some(main.clone())));
        let (mut theme, offering) = with_version();
        let lyrics = theme.templates[0].boxes[0].clone();
        let version = theme.set_mut(Some(offering)).unwrap();
        version[0].boxes.retain(|style| style.role != main);
        version[0].boxes.push(sp_model::BoxStyle { role: role("main"), ..lyrics });
        let open = theme.set(Some(offering))[0].clone();
        assert_eq!(warned(&theme, Some(offering), &open), Some(Warned::NoMain));
        let shown = theme.slide_in_version(&song, offering).expect("the version draws songs");
        assert!(!shown.objects.iter().any(|object| object.role == Some(main.clone())), "as the screens");
        // A template songs are not drawn with is never warned of: the Bible template's boxes
        // are the Bible page's to fill.
        let mut theme = Theme::builtin();
        let bible = theme.bible_template_index();
        theme.templates[bible].boxes.retain(|style| style.role != main);
        theme.templates[bible].songs = false;
        assert_eq!(warned(&theme, None, &theme.templates[bible]), None);
        // The line names the box the words go in, and the window's state gives it.
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut theme = Theme::builtin();
            let mut own = theme.templates[0].boxes.remove(0);
            own.role = role("main");
            own.name = None;
            theme.templates[0].boxes.push(own);
            let state = HomeState { theme_edit: Some(ThemeEdit::of(0, theme)), ..HomeState::default() };
            assert_eq!(
                warning(&state),
                Some(Warning::MainElsewhere { role: role("main"), name: "Main (own box)".to_owned() })
            );
            assert_eq!(warning(&HomeState::default()), None);
            // In a version (the church's shape) the words are left off, and the box called as
            // the Main box is, is the one offered to be made it.
            let (mut theme, offering) = with_version();
            let boxes = &mut theme.set_mut(Some(offering)).unwrap()[0].boxes;
            let mut own = boxes.remove(0);
            own.role = role("main");
            boxes.push(own);
            let mut edit = ThemeEdit::of(0, theme);
            edit.version = Some(offering);
            let state = HomeState { theme_edit: Some(edit), ..HomeState::default() };
            assert_eq!(
                warning(&state),
                Some(Warning::NoMain { own: Some((role("main"), "Main (own box)".to_owned())) })
            );
            // With no such box, there is none to offer: a box is added instead.
            let mut theme = Theme::builtin();
            theme.templates[0].boxes.remove(0);
            let state = HomeState { theme_edit: Some(ThemeEdit::of(0, theme)), ..HomeState::default() };
            assert_eq!(warning(&state), Some(Warning::NoMain { own: None }));
        });
    }

    #[test]
    fn a_template_used_for_bible_never_offers_to_make_a_verse_box_main() {
        let mut theme = Theme::builtin();
        let bible = theme.bible_template_index();
        let open = &mut theme.templates[bible];
        open.songs = true;
        open.boxes[0].role = role("verse");
        let mut edit = ThemeEdit::of(0, theme);
        edit.template = bible;
        let state = HomeState { theme_edit: Some(edit), ..HomeState::default() };
        assert_eq!(warning(&state), None);
    }

    #[test]
    fn a_versions_template_that_leaves_out_words_the_usual_one_shows_is_warned_of() {
        let (mut theme, offering) = with_version();
        let gone = [Role::translation(), Role::translation_reference()];
        for template in theme.set_mut(Some(offering)).unwrap() {
            template.boxes.retain(|style| !gone.contains(&style.role));
        }
        let version = theme.set(Some(offering)).to_vec();
        // Its Two languages has no Translation box, where the usual one has.
        assert_eq!(
            warned(&theme, Some(offering), &version[0]),
            Some(Warned::VersionLeavesOut(vec![Role::translation()]))
        );
        // Its One language shows all the usual One language does.
        assert_eq!(warned(&theme, Some(offering), &version[1]), None);
        // Its Bible template leaves out the second translation's verse and reference.
        assert_eq!(warned(&theme, Some(offering), &version[2]), Some(Warned::VersionLeavesOut(gone.to_vec())));
        // The usual templates are not asked this: what they leave out is the inspector's to say.
        let mut usual = Theme::builtin();
        usual.templates[0].boxes.retain(|style| style.role != Role::translation());
        assert_eq!(warned(&usual, None, &usual.templates[0]), None);
        // Named as the window names the words.
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut edit = ThemeEdit::of(0, theme.clone());
            edit.version = Some(offering);
            let state = HomeState { theme_edit: Some(edit), ..HomeState::default() };
            let Some(Warning::VersionLeavesOut(words)) = warning(&state) else { panic!("a warning") };
            assert_eq!(names(&words), ["Translation"]);
        });
    }

    #[test]
    fn a_template_with_a_box_for_everything_says_nothing() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let show = translated();
            // The built-in theme: Two languages, One language and Bible, each as it comes.
            for at in 0..3 {
                let mut state = HomeState { theme_edit: Some(editing(at, &[])), ..HomeState::default() };
                state.bible.rows = rows(&TWO_BIBLES);
                assert!(of(&state, &show).is_empty(), "template {at}");
            }
            // Not the Theme Editor: nothing is asked.
            assert!(of(&HomeState::default(), &show).is_empty());
        });
    }

    #[test]
    fn a_bible_template_says_which_translations_it_has_no_box_for() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let show = Show::new(Vec::new());
            let gone = [Role::translation(), Role::translation_reference()];
            let mut state = HomeState { theme_edit: Some(editing(2, &gone)), ..HomeState::default() };
            state.bible.rows = rows(&TWO_BIBLES);
            let left_out = of(&state, &show);
            assert_eq!(names(&left_out), ["Translation", "Translation reference"]);
            assert_eq!(left_out[0].role, Role::translation());
            assert_eq!(left_out[1].box_name, "Translation reference", "the role's own label, never a translation");
            // One Bible on the page: its words have their boxes, so nothing is left out.
            state.bible.rows.truncate(1);
            assert!(of(&state, &show).is_empty());
            // A row with no Bible chosen puts nothing on a slide.
            state.bible.rows = rows(&TWO_BIBLES);
            state.bible.rows[1].bible = None;
            assert!(of(&state, &show).is_empty());
            // A song's template is not asked about a Bible passage's words.
            let mut state = HomeState { theme_edit: Some(editing(1, &[])), ..HomeState::default() };
            state.bible.rows = rows(&TWO_BIBLES);
            assert!(of(&state, &show).is_empty());
        });
    }

    #[test]
    fn words_are_called_what_the_main_theme_calls_their_box() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let show = Show::new(Vec::new());
            let mut state = HomeState { theme_edit: Some(editing(2, &[])), ..HomeState::default() };
            // A third Bible, in boxes the main theme named; this theme's template has four.
            state.bible.rows = rows(&[TWO_BIBLES[0], TWO_BIBLES[1], ("text-5", "text-6")]);
            let place = sp_model::SlideRect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
            state.bible.boxes = vec![(role("text-5"), place), (role("text-6"), place)];
            state.bible.box_labels = vec![Some("Spanish verse".to_owned()), None];
            let left_out = of(&state, &show);
            assert_eq!(names(&left_out), ["Spanish verse", "Text 6"]);
            assert_eq!((left_out[0].role.clone(), left_out[0].box_name.as_str()), (role("text-5"), "Spanish verse"));
        });
    }

    #[test]
    fn a_song_template_says_it_leaves_the_translation_out_only_when_a_song_has_one() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let translated = translated();
            let plain = Show::new(vec![Arc::new(parse_song_text("One", "[Verse 1]\nLight rises\n"))]);
            // A theme whose only template for songs has the main language's box alone.
            let mut theme = Theme::builtin();
            theme.templates.remove(0);
            let state = HomeState { theme_edit: Some(ThemeEdit::of(0, theme)), ..HomeState::default() };
            assert_eq!(names(&of(&state, &translated)), ["Translation"]);
            assert!(of(&state, &plain).is_empty(), "no song here has a second language");
            // One language says nothing while Two languages is there to take such a slide.
            let state = HomeState { theme_edit: Some(editing(1, &[])), ..HomeState::default() };
            assert!(of(&state, &translated).is_empty());
            // A version's templates are not asked.
            let mut edit = editing(0, &[Role::translation()]);
            assert_eq!(
                names(&of(&HomeState { theme_edit: Some(edit.clone()), ..HomeState::default() }, &translated)),
                ["Translation"]
            );
            edit.version = Some(sp_model::Uuid::from_u128(7));
            assert!(of(&HomeState { theme_edit: Some(edit), ..HomeState::default() }, &translated).is_empty());
        });
    }

    /// The template at `at` of the built-in theme with its Main box deleted and a box of the
    /// person's own added in its place, as the Theme Editor does it.
    fn main_replaced(at: usize) -> ThemeEdit {
        let mut edit = editing(at, &[]);
        let template = &mut edit.theme.templates[at];
        let mut added = template.style_for(&Role::primary()).expect("a Main box").clone();
        template.boxes.retain(|style| style.role != Role::primary());
        added.role = template.unused_role("Verse Text", &[]);
        template.boxes.push(added);
        edit
    }

    /// The roles a screen drawn with `theme` leaves off a slide carrying `in_use`.
    fn screens_leave_off(theme: &Theme, in_use: &[Role], bible: bool) -> Vec<Role> {
        let words = in_use.iter().map(|role| Object::text(role.clone(), "Words")).collect();
        let slide = Slide { template: bible.then_some(BIBLE_TEMPLATE), ..Slide::new(words) };
        let shown = theme.shown(&slide);
        let kept: Vec<&Role> = shown.objects.iter().filter_map(|object| object.role.as_ref()).collect();
        in_use.iter().filter(|role| !kept.contains(role)).cloned().collect()
    }

    #[test]
    fn a_template_whose_main_box_was_replaced_does_not_say_the_main_words_are_left_out() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let show = translated();
            // The Bible template, its Main box replaced: the verse goes in the new box, so with
            // one Bible or two nothing is said, as nothing is left off the screens.
            let edit = main_replaced(2);
            let theme = edit.theme.clone();
            let mut state = HomeState { theme_edit: Some(edit), ..HomeState::default() };
            for bibles in [&TWO_BIBLES[..1], &TWO_BIBLES[..]] {
                state.bible.rows = rows(bibles);
                assert!(of(&state, &show).is_empty(), "{bibles:?}: {:?}", names(&of(&state, &show)));
                let in_use: Vec<Role> =
                    bibles.iter().flat_map(|(verse, reference)| [role(verse), role(reference)]).collect();
                assert!(screens_leave_off(&theme, &in_use, true).is_empty());
            }
            // A third Bible's words have no box, and the new box is the verse's: those are left
            // out, on the screens and in what is said.
            let three = [TWO_BIBLES[0], TWO_BIBLES[1], ("text-5", "text-6")];
            state.bible.rows = rows(&three);
            assert_eq!(names(&of(&state, &show)), ["Text 5", "Text 6"]);
            let in_use: Vec<Role> =
                three.iter().flat_map(|(verse, reference)| [role(verse), role(reference)]).collect();
            assert_eq!(screens_leave_off(&theme, &in_use, true), [role("text-5"), role("text-6")]);
            // Two languages, its Main box replaced, with a song in both: nothing is said.
            let edit = main_replaced(0);
            let song = [Role::primary(), Role::translation()];
            assert!(screens_leave_off(&edit.theme, &song, false).is_empty());
            let state = HomeState { theme_edit: Some(edit.clone()), ..HomeState::default() };
            assert!(of(&state, &show).is_empty(), "{:?}", names(&of(&state, &show)));
            // With no box of its own to go to, the main words would go over the translation:
            // they are left out, and said to be.
            let mut edit = edit;
            edit.theme.templates[0].boxes.pop();
            assert_eq!(screens_leave_off(&edit.theme, &song, false), [Role::primary()]);
            let state = HomeState { theme_edit: Some(edit), ..HomeState::default() };
            assert_eq!(names(&of(&state, &show)), ["Main"]);
        });
    }

    /// GitHub #3: a song template whose only box is one of its own (its Main box deleted and a
    /// text box added, a lower third for NDI) holds the main words. With a song in two
    /// languages it says it leaves the translation out, as the screens do, rather than nothing
    /// while the screens drew the translation over the main words. A Bible template like it
    /// shows a passage's first translation only, without its reference or the other
    /// translations, and names each of those, with Add a Box to bring it back.
    #[test]
    fn a_template_whose_only_box_is_its_own_says_it_leaves_the_translation_out() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut theme = Theme::builtin();
            theme.templates.remove(0);
            let template = &mut theme.templates[0];
            let mut own = template.style_for(&Role::primary()).expect("a Main box").clone();
            own.role = template.unused_role("Text 2", &[]);
            template.boxes = vec![own];
            let song = [Role::primary(), Role::translation()];
            assert_eq!(screens_leave_off(&theme, &song, false), [Role::translation()]);
            assert!(screens_leave_off(&theme, &song[..1], false).is_empty());
            let state = HomeState { theme_edit: Some(ThemeEdit::of(0, theme)), ..HomeState::default() };
            assert_eq!(names(&of(&state, &translated())), ["Translation"]);
            // The Bible template so, with two Bibles on the Bible page, and with one.
            let mut edit = editing(2, &[]);
            let bible = &mut edit.theme.templates[2];
            let mut own = bible.style_for(&Role::primary()).expect("a Main box").clone();
            own.role = bible.unused_role("Text 2", &[]);
            bible.boxes = vec![own];
            let in_use: Vec<Role> =
                TWO_BIBLES.iter().flat_map(|(verse, reference)| [role(verse), role(reference)]).collect();
            let rest = [Role::reference(), Role::translation(), Role::translation_reference()];
            assert_eq!(screens_leave_off(&edit.theme, &in_use, true), rest);
            assert_eq!(screens_leave_off(&edit.theme, &in_use[..2], true), [Role::reference()]);
            let mut state = HomeState { theme_edit: Some(edit), ..HomeState::default() };
            state.bible.rows = rows(&TWO_BIBLES);
            let show = Show::new(Vec::new());
            assert_eq!(names(&of(&state, &show)), ["Reference", "Translation", "Translation reference"]);
            state.bible.rows.truncate(1);
            assert_eq!(names(&of(&state, &show)), ["Reference"]);
        });
    }

    #[test]
    fn what_is_said_is_what_the_screens_leave_off() {
        // The same rule the screens draw by: every role said to be left out is one the template
        // takes off a slide carrying the roles in use, and no other goes.
        let gone = [Role::translation_reference()];
        let edit = editing(2, &gone);
        let open = edit.open_template().expect("the Bible template");
        let in_use: Vec<Role> =
            TWO_BIBLES.iter().flat_map(|(verse, reference)| [role(verse), role(reference)]).collect();
        let said = roles(&edit.theme, open, &in_use, || false);
        let words = in_use.iter().map(|role| Object::text(role.clone(), "Words")).collect();
        let slide = Slide { template: Some(BIBLE_TEMPLATE), ..Slide::new(words) };
        let shown = edit.theme.shown(&slide);
        let kept: Vec<Role> = shown.objects.iter().filter_map(|object| object.role.clone()).collect();
        let off: Vec<Role> = in_use.iter().filter(|role| !kept.contains(role)).cloned().collect();
        assert_eq!(said, off);
        assert_eq!(said, gone);
    }
}
