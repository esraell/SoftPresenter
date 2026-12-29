use std::sync::Arc;

use sp_model::parse_song_text;

use super::*;

fn show() -> Show {
    Show::new(vec![Arc::new(parse_song_text("One", "A\n\nB\n\nC\n")), Arc::new(parse_song_text("Two", "D\n\nE\n"))])
}

fn at(presentation: usize, slide: usize) -> Option<SlideRef> {
    Some(SlideRef { presentation, slide })
}

/// Puts the presentation in without one of its slides.
fn delete(show: &mut Show, presentation: usize, slide: usize) -> Changes {
    let fewer = show.presentations()[presentation].without_slide(slide).expect("the slide");
    show.put_presentation(presentation, Arc::new(fewer))
}

#[test]
fn starts_with_nothing_live() {
    let s = show();
    assert_eq!(s.live(), None);
    assert!(s.output_enabled());
    assert_eq!(s.selected(), 0);
}

#[test]
fn the_version_changes_when_a_song_is_added_or_replaced_and_only_then() {
    let mut s = show();
    let first = s.version();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::Select(1));
    assert_eq!(s.version(), first, "going live and selecting change no song");
    s.add_presentation(Arc::new(parse_song_text("Three", "F\n")));
    let added = s.version();
    assert_ne!(added, first);
    s.replace_presentation(2, Arc::new(parse_song_text("Three", "G\n")));
    assert_ne!(s.version(), added);
    // Another show never shares a number with this one.
    assert_ne!(show().version(), s.version());
}

#[test]
fn goto_reports_slide_change() {
    let mut s = show();
    let c = s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    assert!(c.slides);
    assert_eq!(s.live(), at(0, 1));
    assert_eq!(s.live_slide().unwrap().1.objects[0].as_text(), Some("B"));
}

#[test]
fn goto_the_live_slide_reports_nothing() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    assert!(!s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 })).slides);
}

#[test]
fn next_with_nothing_live_goes_to_first_of_selected() {
    let mut s = show();
    s.apply(Command::Select(1));
    s.apply(Command::Next);
    assert_eq!(s.live(), at(1, 0));
}

#[test]
fn next_and_previous_stop_at_the_ends() {
    let mut s = show();
    for _ in 0..9 {
        s.apply(Command::Next);
    }
    assert_eq!(s.live(), at(0, 2));
    assert!(!s.apply(Command::Next).slides);
    for _ in 0..9 {
        s.apply(Command::Previous);
    }
    assert_eq!(s.live(), at(0, 0));
    assert!(!s.apply(Command::Previous).slides);
}

#[test]
fn clear_then_next_continues() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    assert!(s.apply(Command::Clear(Layer::Slides)).slides);
    assert_eq!(s.live(), None);
    assert_eq!(s.cursor(), at(0, 0));
    s.apply(Command::Next);
    assert_eq!(s.live(), at(0, 1));
}

#[test]
fn hide_words_keeps_the_slide_live_and_next_shows_the_words_on_the_next() {
    let mut s = show();
    assert_eq!(s.apply(Command::HideWords), Changes::default(), "nothing live, nothing to hide");
    assert!(!s.words_hidden());
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    assert!(s.apply(Command::HideWords).slides);
    assert_eq!(s.live(), at(0, 0), "the slide stays live, and its background with it");
    assert!(s.words_hidden());
    assert_eq!(s.apply(Command::HideWords), Changes::default(), "a second Hide the Words does nothing");
    assert!(s.words_hidden());
    assert!(s.apply(Command::Next).slides);
    assert_eq!(s.live(), at(0, 1));
    assert!(!s.words_hidden(), "the next slide comes with its words");
}

#[test]
fn hidden_words_come_back_with_any_slide_put_on_screen_and_go_with_the_slide() {
    fn hide(s: &mut Show) {
        s.apply(Command::HideWords);
        assert!(s.words_hidden());
    }
    let mut s = show();
    // Clicking the slide on screen brings its words back, and Previous goes back with them.
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    hide(&mut s);
    assert!(s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 })).slides);
    assert!(!s.words_hidden());
    hide(&mut s);
    s.apply(Command::Previous);
    assert_eq!((s.live(), s.words_hidden()), (at(0, 1), false));
    // A command that puts no slide up, or is refused, leaves them hidden.
    hide(&mut s);
    assert_eq!(s.apply(Command::GoTo(SlideRef { presentation: 5, slide: 0 })), Changes::default());
    s.apply(Command::Select(1));
    s.apply(Command::Clear(Layer::Media));
    assert_eq!((s.live(), s.words_hidden()), (at(0, 1), true));
    // A clear takes the slide off, and the hiding with it; Show Again puts it back with its words.
    assert!(s.apply(Command::Clear(Layer::Slides)).slides);
    assert!(!s.words_hidden());
    assert!(s.apply(Command::ShowAgain).slides);
    assert_eq!((s.live(), s.words_hidden()), (at(0, 1), false));
    hide(&mut s);
    assert!(s.apply(Command::ClearAll).slides);
    assert!(!s.words_hidden());
    // The slide taken away by an edit: the words are never hidden with nothing live, and
    // Show Again has nothing to put back (no clear took it off).
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    hide(&mut s);
    s.replace_presentation(0, Arc::new(parse_song_text("One", "A\n")));
    assert_eq!((s.live(), s.words_hidden()), (None, false));
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    s.apply(Command::GoTo(SlideRef { presentation: 1, slide: 1 }));
    hide(&mut s);
    delete(&mut s, 1, 1);
    assert_eq!((s.live(), s.words_hidden()), (None, false));
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    hide(&mut s);
    let without_b = Arc::new(s.presentations()[0].without_slide(1).unwrap());
    s.replace_presentation_following(0, without_b);
    assert_eq!((s.live(), s.words_hidden()), (None, false));
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    // A click build left: Next sets it going, and the words come back with it; Previous
    // taking it back brings them back too.
    let mut song = parse_song_text("Song", "A\n\nB\n");
    let click = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
    song.groups[0].slides[0].objects[0].build_in = Some(click);
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::Next);
    hide(&mut s);
    let changes = s.apply(Command::Next);
    assert!(changes.builds && changes.slides);
    assert_eq!((s.live(), s.build_step(), s.words_hidden()), (at(0, 0), 1, false));
    hide(&mut s);
    let changes = s.apply(Command::Previous);
    assert!(changes.builds && changes.slides);
    assert_eq!((s.live(), s.build_step(), s.words_hidden()), (at(0, 0), 0, false));
}

#[test]
fn next_or_previous_with_nowhere_to_go_leaves_the_words_hidden() {
    fn hide(s: &mut Show) {
        s.apply(Command::HideWords);
        assert!(s.words_hidden());
    }
    // The song's last slide, its words hidden (the background left up after the song): Next,
    // pressed or sent by a timer, changes nothing, and says so before it is pressed.
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    hide(&mut s);
    for _ in 0..2 {
        assert_eq!(s.next_on_screen(), None);
        assert_eq!(s.apply(Command::Next), Changes::default());
        assert_eq!((s.live(), s.words_hidden()), (at(0, 2), true));
    }
    // Show Again, or a click on the slide, still brings them back.
    assert!(s.apply(Command::ShowAgain).slides);
    hide(&mut s);
    assert!(s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 })).slides);
    assert!(!s.words_hidden());
    // Previous on the first slide: the same.
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    hide(&mut s);
    assert_eq!(s.apply(Command::Previous), Changes::default());
    assert_eq!((s.live(), s.words_hidden()), (at(0, 0), true));
    // A song that loops has somewhere to go: Next goes round, with the words.
    let mut song = parse_song_text("Notices", "A\n\nB\n");
    song.loops = true;
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    hide(&mut s);
    assert!(s.apply(Command::Next).slides);
    assert_eq!((s.live(), s.words_hidden()), (at(0, 0), false));
    // The same slide at another place in an arrangement is somewhere to go (Verse 1, Chorus,
    // Verse 2 switched off, Chorus): Next onto the second chorus, and Previous back onto the
    // first, bring the words back.
    let mut s = arranged();
    let mut song = (*s.presentations()[0]).clone();
    song.groups[2].slides[0].enabled = false;
    s.replace_presentation(0, Arc::new(song));
    s.apply(Command::GoToStep { presentation: 0, step: 1 });
    hide(&mut s);
    assert!(s.apply(Command::Next).slides);
    assert_eq!((s.live(), s.position(), s.words_hidden()), (at(0, 1), Some((3, 4)), false));
    hide(&mut s);
    assert!(s.apply(Command::Previous).slides);
    assert_eq!((s.live(), s.position(), s.words_hidden()), (at(0, 1), Some((1, 4)), false));
    // So does a song that loops going round from its last chorus onto its first (Verse 1
    // switched off).
    let mut s = arranged();
    let mut song = (*s.presentations()[0]).clone();
    song.loops = true;
    song.groups[0].slides[0].enabled = false;
    s.replace_presentation(0, Arc::new(song));
    s.apply(Command::GoToStep { presentation: 0, step: 3 });
    hide(&mut s);
    assert!(s.apply(Command::Next).slides);
    assert_eq!((s.live(), s.position(), s.words_hidden()), (at(0, 1), Some((1, 4)), false));
}

#[test]
fn next_on_screen_names_the_same_slide_at_another_place_only_while_its_words_are_hidden() {
    // Verse 1, Chorus, Verse 2 switched off, Chorus: from the first chorus, Next goes on to the
    // second, the same slide.
    let mut s = arranged();
    let mut song = (*s.presentations()[0]).clone();
    song.groups[2].slides[0].enabled = false;
    s.replace_presentation(0, Arc::new(song));
    s.apply(Command::GoToStep { presentation: 0, step: 1 });
    // Its words showing: Next changes nothing the room sees, and the line names nothing.
    assert_eq!(s.next_on_screen(), None);
    assert_eq!(s.apply(Command::Next), Changes::default());
    // Its words hidden: Next brings them back, and the line names the chorus.
    s.apply(Command::GoToStep { presentation: 0, step: 1 });
    s.apply(Command::HideWords);
    assert_eq!(s.next_on_screen(), at(0, 1));
    assert!(s.apply(Command::Next).slides);
    assert_eq!((s.live(), s.position(), s.words_hidden()), (at(0, 1), Some((3, 4)), false));
    // At the arrangement's end, hidden: nowhere to go, and nothing named.
    s.apply(Command::HideWords);
    assert_eq!(s.next_on_screen(), None);
    assert_eq!(s.apply(Command::Next), Changes::default());
    assert!(s.words_hidden());
}

#[test]
fn next_through_a_repeated_slide_keeps_edits_waiting_for_a_click() {
    let mut s = arranged();
    let mut song = (*s.presentations()[0]).clone();
    song.groups[2].slides[0].enabled = false;
    s.replace_presentation(0, Arc::new(song));
    s.apply(Command::GoToStep { presentation: 0, step: 1 });
    let before = s.live_slide().unwrap().1.clone();
    let changed = s.presentations()[0].with_slide_text(1, "Edited chorus", "").unwrap();
    assert_eq!(s.edit_presentation(0, Arc::new(changed), false), Changes::default());

    assert_eq!(s.apply(Command::Next), Changes::default());
    assert_eq!(s.position(), Some((3, 4)));
    assert_eq!(s.live_slide().unwrap().1, &before);

    let changes = s.apply(Command::GoToStep { presentation: 0, step: 3 });
    assert!(changes.slides && changes.reselected);
    assert_eq!(s.live_slide().unwrap().1.texts()[0].1, "Edited chorus");
}

#[test]
fn show_again_brings_back_hidden_words_or_the_slide_a_clear_took() {
    let mut s = show();
    assert_eq!(s.apply(Command::ShowAgain), Changes::default(), "nothing has been shown");
    assert_eq!(s.live(), None);
    // Hidden words come back; with the words showing, it does nothing.
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    s.apply(Command::HideWords);
    assert!(s.apply(Command::ShowAgain).slides);
    assert_eq!((s.live(), s.words_hidden()), (at(0, 0), false));
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    // A cleared slide goes back up, and Next carries on from it.
    s.apply(Command::Clear(Layer::Slides));
    assert!(s.apply(Command::ShowAgain).slides);
    assert_eq!(s.live(), at(0, 0));
    s.apply(Command::Next);
    assert_eq!(s.live(), at(0, 1));
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    s.apply(Command::ClearAll);
    assert!(s.apply(Command::ShowAgain).slides);
    assert_eq!(s.live(), at(0, 0));
    // Once it is back, another Show Again does nothing.
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    // Another slide up and cleared since: that later slide comes back. A clear with nothing
    // up, or a picture shown meanwhile, doesn't change which.
    s.add_media(picture("a.png"));
    s.apply(Command::Clear(Layer::Slides));
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    s.apply(Command::Clear(Layer::Slides));
    s.apply(Command::Clear(Layer::Slides));
    s.apply(Command::ShowMedia(0));
    assert!(s.apply(Command::ShowAgain).slides);
    assert_eq!((s.live(), s.live_media()), (at(0, 2), Some(0)));
    // In an arrangement, the same chorus comes back, and Next goes on from it.
    let mut s = arranged();
    s.apply(Command::GoToStep { presentation: 0, step: 1 });
    s.apply(Command::ClearAll);
    s.apply(Command::ShowAgain);
    assert_eq!((s.live(), s.position()), (at(0, 1), Some((1, 4))));
    s.apply(Command::Next);
    assert_eq!(s.live(), at(0, 2), "Verse 2, after the first chorus");
}

#[test]
fn show_again_after_the_slides_changed_shows_nothing_wrong() {
    // The song cleared changed to a shorter one (the call the app makes when a song changes):
    // its slide is gone, so nothing goes up.
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    s.apply(Command::Clear(Layer::Slides));
    s.replace_presentation(0, Arc::new(parse_song_text("One", "A\n")));
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    assert_eq!(s.live(), None);
    // Another song, or Bible passage, in its place, as long: its slide there was never shown.
    let mut s = show();
    let before = s.presentations()[0].clone();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::Clear(Layer::Slides));
    s.replace_presentation(0, Arc::new(parse_song_text("Other", "X\n\nY\n\nZ\n")));
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    assert_eq!(s.live(), None);
    // That Show Again let go of it: the first song back in its place shows nothing either.
    s.replace_presentation(0, before.clone());
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    // A slide taken out before it: the same slide goes back, at its new place.
    let mut s = Show::new(vec![before.clone()]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::Clear(Layer::Slides));
    s.replace_presentation_following(0, Arc::new(before.without_slide(0).unwrap()));
    assert!(s.apply(Command::ShowAgain).slides);
    assert_eq!(s.live(), at(0, 0));
    assert_eq!(s.live_slide().unwrap().1.objects[0].as_text(), Some("B"));
    // The slide itself taken out, or switched off: nothing goes up.
    let mut s = Show::new(vec![before.clone()]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::Clear(Layer::Slides));
    s.replace_presentation_following(0, Arc::new(before.without_slide(1).unwrap()));
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    assert_eq!(s.live(), None);
    let mut s = Show::new(vec![before.clone()]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::Clear(Layer::Slides));
    let mut off = (*before).clone();
    off.groups[0].slides[1].enabled = false;
    s.replace_presentation(0, Arc::new(off));
    assert_eq!(s.apply(Command::ShowAgain), Changes::default());
    assert_eq!(s.live(), None);
}

#[test]
fn clear_on_the_last_slide_then_next_shows_it_again() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    s.apply(Command::ClearAll);
    assert!(s.apply(Command::Next).slides);
    assert_eq!(s.live(), at(0, 2));
}

#[test]
fn clear_then_previous_goes_back_one() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    s.apply(Command::ClearAll);
    s.apply(Command::Previous);
    assert_eq!(s.live(), at(0, 1));
}

#[test]
fn previous_with_no_cursor_does_nothing() {
    let mut s = show();
    assert!(!s.apply(Command::Previous).slides);
    assert_eq!(s.live(), None);
}

#[test]
fn clear_when_already_clear_reports_nothing() {
    let mut s = show();
    assert!(!s.apply(Command::ClearAll).slides);
}

#[test]
fn clearing_another_layer_keeps_the_slide() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    assert!(!s.apply(Command::Clear(Layer::Media)).slides);
    assert_eq!(s.live(), at(0, 1));
}

#[test]
fn select_does_not_change_live() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    let c = s.apply(Command::Select(1));
    assert!(c.selection && !c.slides);
    assert_eq!(s.live(), at(0, 2));
    assert_eq!(s.selected(), 1);
}

#[test]
fn next_follows_the_live_song_not_the_selected_one() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    s.apply(Command::Select(1));
    s.apply(Command::Next);
    assert_eq!(s.live(), at(0, 1));
}

#[test]
fn first_and_last_use_the_selected_presentation() {
    let mut s = show();
    s.apply(Command::Select(1));
    s.apply(Command::Last);
    assert_eq!(s.live(), at(1, 1));
    s.apply(Command::First);
    assert_eq!(s.live(), at(1, 0));
}

#[test]
fn out_of_range_is_ignored() {
    let mut s = show();
    assert!(!s.apply(Command::GoTo(SlideRef { presentation: 5, slide: 0 })).slides);
    assert!(!s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 3 })).slides);
    assert!(!s.apply(Command::Select(9)).selection);
    assert_eq!(s.live(), None);
}

#[test]
fn output_toggle() {
    let mut s = show();
    assert!(s.apply(Command::SetOutputEnabled(false)).output_enabled);
    assert!(!s.apply(Command::SetOutputEnabled(false)).output_enabled);
    assert!(!s.output_enabled());
}

#[test]
fn empty_show_never_panics() {
    let mut s = Show::new(vec![]);
    for c in [
        Command::Next,
        Command::Previous,
        Command::First,
        Command::Last,
        Command::ClearAll,
        Command::Select(0),
        Command::HideWords,
        Command::ShowAgain,
    ] {
        assert_eq!(s.apply(c), Changes::default());
    }
}

#[test]
fn a_song_without_slides_is_skipped() {
    let mut s = Show::new(vec![Arc::new(parse_song_text("Empty", ""))]);
    for c in [Command::Next, Command::First, Command::Last] {
        assert!(!s.apply(c).slides);
    }
}

fn picture(name: &str) -> sp_model::MediaItem {
    sp_model::MediaItem::new(name.to_owned(), name.into())
}

/// The screen of a phone starts whole, whether its tile is new or was another input's; a fit a
/// person chose stays, whatever the phone does. A camera fills the screen, as ever.
#[test]
fn a_new_airplay_tile_is_shown_whole_until_a_person_chooses() {
    use sp_model::ImageFit::{Fill, Fit};
    let input = |source: Option<&str>| {
        let settings = sp_model::NdiMedia { source: source.map(str::to_owned), muted: false };
        MediaItem::ndi(Uuid::new_v4(), "Input".to_owned(), settings)
    };
    let airplay = sp_model::AIRPLAY_SOURCE;
    let mut s = show();
    let phone = s.add_media(input(Some(airplay)));
    let camera = s.add_media(input(Some("PC (Camera 1)")));
    let unset = s.add_media(input(None));
    assert_eq!([phone, camera, unset].map(|at| s.media()[at].fit), [Fit, Fill, Fill]);
    // The operator's own choice: neither its shape nor choosing the same input again changes it.
    s.set_media_look(phone, Some(Fill), true);
    let id = s.media()[phone].id;
    assert_eq!(s.fit_media_by_shape(id, (886, 1920)), None);
    s.set_media_ndi_source(phone, airplay.to_owned(), "AirPlay".to_owned());
    assert_eq!(s.media()[phone].fit, Fill);
    // Another input's tile that becomes AirPlay, and one that becomes another camera's.
    s.set_media_ndi_source(unset, airplay.to_owned(), "AirPlay".to_owned());
    s.set_media_ndi_source(camera, "PC (Camera 2)".to_owned(), "Camera 2".to_owned());
    assert_eq!([camera, unset].map(|at| s.media()[at].fit), [Fill, Fit]);
    // An AirPlay tile that becomes a camera's stays as it was shown.
    s.set_media_ndi_source(unset, "PC (Camera 3)".to_owned(), "Camera 3".to_owned());
    assert_eq!(s.media()[unset].fit, Fit);
}

#[test]
fn the_media_version_changes_with_each_change_of_the_list_and_only_then() {
    let mut s = show();
    let version = std::cell::Cell::new(s.media_version());
    let changed = |s: &Show| version.replace(s.media_version()) != s.media_version();
    let look = (sp_model::ImageFit::Fit, false);
    s.add_media(picture("a.png"));
    assert!(changed(&s), "added");
    s.add_media(MediaItem::ndi(Uuid::new_v4(), "Camera".to_owned(), sp_model::NdiMedia::default()));
    assert!(changed(&s), "added");
    let (a, camera) = (s.media()[0].id, s.media()[1].id);
    s.set_media_look(0, Some(s.media()[0].fit), s.media()[0].looping);
    assert!(changed(&s), "its fit chosen, though it is the one it had");
    s.set_media_look(0, Some(look.0), look.1);
    assert!(changed(&s), "how it is shown");
    s.set_media_name(a, "Cross".to_owned());
    assert!(changed(&s), "its name");
    s.set_media_file(0, "Cross".to_owned(), "b.png".into());
    assert!(changed(&s), "its file");
    let video = sp_model::VideoSettings { end_action: Some(sp_model::VideoEnd::Loop), ..Default::default() };
    s.set_media_video(a, video);
    assert!(changed(&s), "its video settings");
    s.set_media_ndi_source(1, "PC (OBS)".to_owned(), "OBS".to_owned());
    assert!(changed(&s), "its source");
    s.set_media_ndi_muted(camera, true);
    assert!(changed(&s), "its sound");
    s.reorder_media(&[1, 0]);
    assert!(changed(&s), "their order");
    s.remove_media(1);
    assert!(changed(&s), "taken out");
    // Shown and taken off, asked for what is so already, and a song's change: the list is as it was.
    s.apply(Command::ShowMedia(0));
    s.apply(Command::Clear(Layer::Media));
    s.set_media_ndi_muted(camera, true);
    s.reorder_media(&[0]);
    s.remove_media(9);
    s.add_presentation(Arc::new(parse_song_text("Three", "F\n")));
    assert!(!changed(&s));
}

#[test]
fn media_is_added_in_order_and_nothing_is_live() {
    let mut s = show();
    assert_eq!(s.add_media(picture("a.png")), 0);
    assert_eq!(s.add_media(picture("b.png")), 1);
    assert_eq!(s.media().len(), 2);
    assert_eq!(s.live_media(), None);
}

#[test]
fn showing_media_reports_a_media_change_and_leaves_the_slide() {
    let mut s = show();
    s.add_media(picture("a.png"));
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    let c = s.apply(Command::ShowMedia(0));
    assert!(c.media && !c.slides);
    assert_eq!(s.live_media(), Some(0));
    assert_eq!(s.live(), at(0, 1));
    assert!(!s.apply(Command::ShowMedia(0)).media, "showing what is already showing changes nothing");
    assert!(!s.apply(Command::ShowMedia(7)).media, "there is no media 7");
}

#[test]
fn a_new_video_taller_than_wide_is_shown_whole_unless_its_fit_was_chosen() {
    use sp_model::ImageFit;
    let mut s = show();
    let mut add = |item: sp_model::MediaItem| (item.id, s.add_media(item));
    let (tall, tall_at) = add(picture("tall.mp4"));
    let (wide, wide_at) = add(picture("wide.mp4"));
    let (square, square_at) = add(picture("square.mp4"));
    let (filled, filled_at) = add(picture("filled.mp4"));
    let (looped, looped_at) = add(picture("looped.mp4"));
    let (kept, kept_at) = add(picture("kept.mp4").with_fit(ImageFit::Fill));
    s.apply(Command::ShowMedia(tall_at));
    assert_eq!(s.set_media_look(filled_at, Some(ImageFit::Fill), true), Changes::default(), "as it was, but chosen");
    s.set_media_look(looped_at, None, false);
    assert!(s.fit_media_by_shape(tall, (1080, 1920)).is_some_and(|c| c.media), "it is on screen");
    assert_eq!(s.fit_media_by_shape(wide, (1920, 1080)), Some(Changes::default()));
    assert_eq!(s.fit_media_by_shape(square, (1080, 1080)), Some(Changes::default()));
    assert_eq!(s.fit_media_by_shape(filled, (1080, 1920)), None, "chosen by a person");
    assert_eq!(s.fit_media_by_shape(kept, (1080, 1920)), None, "kept with it");
    assert!(s.fit_media_by_shape(looped, (1080, 1920)).is_some(), "looping chooses no fit");
    assert_eq!(s.fit_media_by_shape(wide, (1080, 1920)), None, "once");
    let fits = [tall_at, wide_at, square_at, filled_at, looped_at, kept_at].map(|at| s.media()[at].fit);
    use ImageFit::{Fill, Fit};
    assert_eq!(fits, [Fit, Fill, Fill, Fill, Fit, Fill]);
    assert!(!s.media()[looped_at].looping);
}

#[test]
fn layers_clear_separately_and_clear_all_clears_both() {
    let mut s = show();
    s.add_media(picture("a.png"));
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    s.apply(Command::ShowMedia(0));

    let c = s.apply(Command::Clear(Layer::Media));
    assert!(c.media && !c.slides);
    assert_eq!(s.live_media(), None);
    assert_eq!(s.live(), at(0, 0));

    s.apply(Command::ShowMedia(0));
    let c = s.apply(Command::Clear(Layer::Slides));
    assert!(c.slides && !c.media);
    assert_eq!(s.live_media(), Some(0));

    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    let c = s.apply(Command::ClearAll);
    assert!(c.slides && c.media);
    assert_eq!((s.live(), s.live_media()), (None, None));
    assert_eq!(s.apply(Command::ClearAll), Changes::default());
}

#[test]
fn anything_live_says_whether_the_screen_is_empty() {
    let mut s = show();
    assert!(!s.anything_live());
    s.add_media(picture("a.png"));
    s.apply(Command::ShowMedia(0));
    assert!(s.anything_live());
    s.apply(Command::ClearAll);
    s.apply(Command::Next);
    assert!(s.anything_live());
}

#[test]
fn replacing_a_presentation_keeps_what_is_live_when_it_still_exists() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    // Same number of slides: the live slide stays, now with the new words.
    let c = s.replace_presentation(0, Arc::new(parse_song_text("One", "A\n\nB\n\nEdited\n")));
    assert!(c.slides, "the live slide's words changed");
    assert_eq!(s.live(), at(0, 2));
    assert_eq!(s.live_slide().unwrap().1.objects[0].as_text(), Some("Edited"));
    // Fewer slides: the live slide is gone, so the layer is cleared.
    let c = s.replace_presentation(0, Arc::new(parse_song_text("One", "A\n")));
    assert!(c.slides);
    assert_eq!(s.live(), None);
    assert_eq!(s.cursor(), None);
    // Out of range: nothing happens.
    assert_eq!(s.replace_presentation(9, Arc::new(parse_song_text("X", "A\n"))), Changes::default());
}

#[test]
fn replacing_a_presentation_that_is_not_live_changes_no_layer() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    let c = s.replace_presentation(1, Arc::new(parse_song_text("Two", "New\n")));
    assert!(!c.slides);
    assert_eq!(s.presentations()[1].slide(0).unwrap().1.objects[0].as_text(), Some("New"));
}

#[test]
fn disabled_slides_are_stepped_over_and_cannot_be_shown() {
    let mut song = parse_song_text("One", "[Verse 1]\nA\n\nB\n\nC\n\n[Chorus]\nD\n\nE\n");
    // B and D are disabled.
    song.groups[0].slides[1].enabled = false;
    song.groups[1].slides[0].enabled = false;
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::Next);
    assert_eq!(s.live(), at(0, 0));
    s.apply(Command::Next);
    assert_eq!(s.live(), at(0, 2), "B is skipped");
    s.apply(Command::Next);
    assert_eq!(s.live(), at(0, 4), "D is skipped");
    assert!(!s.apply(Command::Next).slides, "the end of the song");
    s.apply(Command::Previous);
    assert_eq!(s.live(), at(0, 2));
    // Clicking a disabled slide does nothing.
    assert!(!s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 })).slides);
    // The chorus key lands on the chorus's first slide that is not disabled.
    assert_eq!(s.group_start(&["chorus"]), at(0, 4));
}

#[test]
fn removing_or_adding_a_slide_before_the_live_one_keeps_it_live() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    let whole = s.presentations()[0].clone();
    delete(&mut s, 0, 0);
    assert_eq!(s.live(), at(0, 1));
    s.put_presentation(0, whole);
    assert_eq!(s.live(), at(0, 2));
    // Another song's slides do not move it.
    delete(&mut s, 1, 0);
    assert_eq!(s.live(), at(0, 2));
    // Removing the live slide takes it off the screen.
    assert!(delete(&mut s, 0, 2).slides);
    assert_eq!(s.live(), None);
}

/// The slide on screen, or last on it before a clear, deleted: Next puts on the one after it,
/// never the song's first again.
#[test]
fn next_goes_on_past_a_slide_deleted_while_it_was_on_screen() {
    let words = |s: &Show| s.live_slide().and_then(|(_, slide)| slide.objects[0].as_text().map(str::to_owned));
    let song = || Show::new(vec![Arc::new(parse_song_text("One", "A\n\nB\n\nC\n\nD\n"))]);
    for cleared in [false, true] {
        for (gone, next) in [(0, "B"), (1, "C"), (2, "D")] {
            let mut s = song();
            s.apply(Command::GoTo(SlideRef { presentation: 0, slide: gone }));
            if cleared {
                s.apply(Command::ClearAll);
            }
            delete(&mut s, 0, gone);
            assert_eq!(s.live(), None);
            assert_eq!(s.apply(Command::ShowAgain), Changes::default(), "it is gone");
            s.apply(Command::Next);
            assert_eq!(words(&s).as_deref(), Some(next), "slide {gone} deleted, cleared {cleared}");
        }
    }
    // The last: the song is at its end.
    let mut s = song();
    s.apply(Command::Last);
    delete(&mut s, 0, 3);
    assert_eq!((s.live(), s.upcoming()), (None, None));
    // It and the one before it, at once.
    let mut s = song();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    let fewer = s.presentations()[0].without_slide(2).and_then(|song| song.without_slide(1)).unwrap();
    s.put_presentation(0, Arc::new(fewer));
    s.apply(Command::Next);
    assert_eq!(words(&s).as_deref(), Some("D"));
    // Another version, none of its slides the same: nothing to go on from.
    let mut s = song();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    s.replace_presentation_following(0, Arc::new(parse_song_text("One", "E\n\nF\n\nG\n\nH\n")));
    assert_eq!((s.live(), s.cursor()), (None, None));
}

/// Previous after that puts on the slide before the one deleted, as it did while that one was up,
/// not the slide before that; the two read-outs of Previous say the same.
#[test]
fn previous_goes_back_to_the_slide_before_one_deleted() {
    for cleared in [false, true] {
        let mut s = Show::new(vec![Arc::new(parse_song_text("One", "A\n\nB\n\nC\n\nD\n"))]);
        s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
        if cleared {
            s.apply(Command::ClearAll);
        }
        delete(&mut s, 0, 2);
        assert_eq!((s.preceding(), s.previous_on_screen()), (at(0, 1), at(0, 1)), "cleared {cleared}");
        // Another slide deleted meanwhile leaves it so.
        delete(&mut s, 0, 0);
        s.apply(Command::Previous);
        assert_eq!(s.live(), at(0, 0), "B, cleared {cleared}");
        // A clear after that is as ever: back from B is A, and B is the first now.
        s.apply(Command::ClearAll);
        assert_eq!(s.preceding(), None);
    }
    // The slide before is switched off: the one before that.
    let mut song = parse_song_text("One", "A\n\nB\n\nC\n\nD\n");
    song.groups[0].slides[1].enabled = false;
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    delete(&mut s, 0, 2);
    s.apply(Command::Previous);
    assert_eq!(s.live(), at(0, 0));
}

/// The same in an arrangement: what was sung before the slide says where Next goes on.
#[test]
fn next_goes_on_in_the_order_sung_past_a_slide_deleted() {
    let mut song = parse_song_text("One", "[Verse 1]\nOne\n\n[Chorus]\nSing\n\n[Verse 2]\nTwo\n\n[Verse 3]\nThree\n");
    let [one, chorus, two, three] = [0, 1, 2, 3].map(|at| song.groups[at].id);
    let mut sung = song.new_arrangement(|n| format!("Arrangement {n}"));
    sung.groups = vec![one, chorus, two, chorus, three, chorus];
    song.arrangement = Some(sung.id);
    song.arrangements.push(sung);
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::GoToStep { presentation: 0, step: 4 });
    delete(&mut s, 0, 3);
    // From the second chorus on, not the first: the last chorus, and not Verse 2.
    assert_eq!(s.position(), Some((3, 5)));
    s.apply(Command::Next);
    assert_eq!((s.live(), s.position()), (at(0, 1), Some((4, 5))));
}

#[test]
fn media_put_in_another_order_keeps_the_one_on_screen() {
    let mut s = show();
    for name in ["a", "b", "c"] {
        s.add_media(sp_model::MediaItem::new(name.to_owned(), name.into()));
    }
    s.apply(Command::ShowMedia(2));
    let names = |s: &Show| s.media().iter().map(|item| item.name.clone()).collect::<Vec<_>>();
    assert!(s.reorder_media(&[2, 0, 1]));
    assert_eq!(names(&s), ["c", "a", "b"]);
    assert_eq!(s.live_media(), Some(0), "the same picture, at its new place");
    assert!(!s.reorder_media(&[0, 1, 2]), "the order it has changes nothing");
    for wrong in [&[0, 1][..], &[0, 0, 1], &[0, 1, 3]] {
        assert!(!s.reorder_media(wrong), "{wrong:?} is not every item once");
    }
    assert_eq!((names(&s), s.live_media()), (vec!["c".to_owned(), "a".to_owned(), "b".to_owned()], Some(0)));
}

#[test]
fn removing_a_picture_keeps_the_one_on_screen_or_takes_it_off() {
    let mut s = show();
    for name in ["a", "b", "c"] {
        s.add_media(sp_model::MediaItem::new(name.to_owned(), name.into()));
    }
    s.apply(Command::ShowMedia(2));
    s.remove_media(0);
    assert_eq!((s.live_media(), s.media().len()), (Some(1), 2));
    assert!(s.remove_media(1).media);
    assert_eq!(s.live_media(), None);
}

#[test]
fn a_replaced_presentation_keeps_the_live_slide_by_its_id() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    let before = s.presentations()[0].clone();
    // The first slide is removed, then put back: B stays live through both.
    let shorter = Arc::new(before.without_slide(0).unwrap());
    assert!(s.replace_presentation_following(0, shorter).slides);
    assert_eq!(s.live(), at(0, 0));
    assert_eq!(s.live_slide().unwrap().1.objects[0].as_text(), Some("B"));
    s.replace_presentation_following(0, before.clone());
    assert_eq!(s.live(), at(0, 1));
    assert_eq!(s.live_slide().unwrap().1.objects[0].as_text(), Some("B"));
    // A version without the live slide takes it off the screen.
    let without_b = Arc::new(before.without_slide(1).unwrap());
    s.replace_presentation_following(0, without_b);
    assert_eq!(s.live(), None);
}

#[test]
fn a_replaced_presentation_keeps_its_last_slide_live_when_one_before_it_goes() {
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    s.apply(Command::HideWords);
    let before = s.presentations()[0].clone();
    // A goes: C, the last slide, is now the second, and stays live, its words still hidden, and
    // the place Next goes on from.
    assert!(s.replace_presentation_following(0, Arc::new(before.without_slide(0).unwrap())).slides);
    assert_eq!((s.live(), s.cursor()), (at(0, 1), at(0, 1)));
    assert_eq!(s.live_slide().unwrap().1.objects[0].as_text(), Some("C"));
    assert!(s.words_hidden(), "the words stay hidden");
}

/// Verse 1, Chorus, Verse 2 (one slide each), arranged Verse 1, Chorus, Verse 2, Chorus.
fn arranged() -> Show {
    let mut song = parse_song_text("Song", "[Verse 1]\nA\n\n[Chorus]\nC\n\n[Verse 2]\nD\n");
    let (v1, chorus, v2) = (song.groups[0].id, song.groups[1].id, song.groups[2].id);
    let mut arrangement = song.new_arrangement(|n| format!("Arrangement {n}"));
    arrangement.groups = vec![v1, chorus, v2, chorus];
    song.arrangement = Some(arrangement.id);
    song.arrangements.push(arrangement);
    Show::new(vec![Arc::new(song)])
}

#[test]
fn next_follows_the_arrangement_and_knows_which_chorus_it_is_on() {
    let mut s = arranged();
    s.apply(Command::Next);
    assert_eq!((s.live(), s.position()), (at(0, 0), Some((0, 4))));
    s.apply(Command::Next);
    assert_eq!((s.live(), s.position()), (at(0, 1), Some((1, 4))), "the first chorus");
    assert_eq!(s.upcoming(), at(0, 2));
    s.apply(Command::Next);
    assert_eq!(s.live(), at(0, 2));
    s.apply(Command::Next);
    assert_eq!((s.live(), s.position()), (at(0, 1), Some((3, 4))), "the second chorus");
    assert_eq!(s.upcoming(), None, "the end of the arrangement");
    assert!(!s.apply(Command::Next).slides);
    s.apply(Command::Previous);
    assert_eq!(s.live(), at(0, 2));
    // Clicking the chorus from Verse 2 lands on the chorus after it, and Last on the last one.
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    assert_eq!(s.position(), Some((3, 4)));
    s.apply(Command::First);
    s.apply(Command::GoToStep { presentation: 0, step: 1 });
    assert_eq!((s.live(), s.position()), (at(0, 1), Some((1, 4))));
    s.apply(Command::Last);
    assert_eq!(s.position(), Some((3, 4)));
}

#[test]
fn a_disabled_slide_is_passed_over_in_the_arrangement() {
    let mut s = arranged();
    let mut song = (*s.presentations()[0]).clone();
    song.groups[2].slides[0].enabled = false;
    s.replace_presentation(0, Arc::new(song));
    s.apply(Command::GoToStep { presentation: 0, step: 1 });
    // Verse 2 is disabled: Next goes from the first chorus to the second, the same slide.
    assert!(!s.apply(Command::Next).slides, "the same slide stays on screen");
    assert_eq!(s.position(), Some((3, 4)));
}

#[test]
fn a_deleted_group_or_an_undo_keeps_the_place_in_the_arrangement() {
    let mut s = arranged();
    s.apply(Command::GoToStep { presentation: 0, step: 3 });
    let before = s.presentations()[0].clone();
    // Verse 2 is deleted: the arrangement is Verse 1, Chorus, Chorus, and the second chorus is on.
    let without_v2 = Arc::new(before.without_slide(2).unwrap());
    s.replace_presentation_following(0, without_v2);
    assert_eq!((s.live(), s.position()), (at(0, 1), Some((2, 3))));
    // Undo puts Verse 2 back; the second chorus is still the one on screen.
    s.replace_presentation_following(0, before);
    assert_eq!((s.live(), s.position()), (at(0, 1), Some((3, 4))));
}

#[test]
fn another_presentation_put_in_its_place_keeps_a_songs_place_in_its_arrangement() {
    // Verse 1, Chorus, Verse 2, Chorus, Verse 3, on its second chorus, with a Bible passage, say,
    // put in another place by its slides' ids (`replace_presentation_following`) or by place: Next
    // goes on to Verse 3, never back to Verse 2 after the first chorus. On screen, and cleared.
    let mut song = parse_song_text("Song", "[Verse 1]\nA\n\n[Chorus]\nC\n\n[Verse 2]\nD\n\n[Verse 3]\nE\n");
    let ids: Vec<sp_model::Uuid> = song.groups.iter().map(|group| group.id).collect();
    let mut arrangement = song.new_arrangement(|n| format!("Arrangement {n}"));
    arrangement.groups = vec![ids[0], ids[1], ids[2], ids[1], ids[3]];
    song.arrangement = Some(arrangement.id);
    song.arrangements.push(arrangement);
    let song = Arc::new(song);
    for (cleared, following) in [(false, true), (true, true), (false, false), (true, false)] {
        let mut s = Show::new(vec![song.clone(), Arc::new(parse_song_text("Bible", "X\n\nY\n"))]);
        s.apply(Command::GoToStep { presentation: 0, step: 3 });
        if cleared {
            s.apply(Command::Clear(Layer::Slides));
        }
        assert_eq!((s.cursor(), s.position()), (at(0, 1), Some((3, 5))), "the second chorus");
        let passage = Arc::new(parse_song_text("Bible", "Z\n\nW\n"));
        if following {
            s.replace_presentation_following(1, passage);
        } else {
            s.replace_presentation(1, passage);
        }
        assert_eq!(s.position(), Some((3, 5)), "cleared {cleared}, following {following}: still the second chorus");
        assert_eq!(s.upcoming(), at(0, 3), "Verse 3 is next");
        s.apply(Command::Next);
        assert_eq!((s.live(), s.position()), (at(0, 3), Some((4, 5))), "cleared {cleared}, following {following}");
    }
}

#[test]
fn next_sets_a_slides_click_builds_going_before_moving_on() {
    let mut song = parse_song_text("Song", "A\n\nB\n");
    let click = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
    song.groups[0].slides[0].objects[0].build_in = Some(click);
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::Next);
    assert_eq!((s.live(), s.build_step(), s.builds_left()), (at(0, 0), 0, true));
    let changes = s.apply(Command::Next);
    assert!(changes.builds && !changes.slides);
    assert_eq!((s.live(), s.build_step(), s.builds_left()), (at(0, 0), 1, false));
    // Previous takes the build back before going to the slide before.
    assert!(s.apply(Command::Previous).builds);
    assert_eq!(s.build_step(), 0);
    s.apply(Command::Next);
    s.apply(Command::Next);
    assert_eq!((s.live(), s.build_step()), (at(0, 1), 0), "a new slide starts with no builds done");
}

#[test]
fn a_song_that_loops_goes_back_to_its_first_slide() {
    let mut song = parse_song_text("Notices", "A\n\nB\n\nC\n");
    song.loops = true;
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    assert_eq!(s.upcoming(), at(0, 0));
    assert!(s.apply(Command::Next).slides);
    assert_eq!(s.live(), at(0, 0));
}

#[test]
fn the_slide_on_screen_follows_its_slide_when_slides_are_moved() {
    let mut show = show();
    show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    // Slide 0 went to place 2; the others moved up.
    let turned = |show: &Show, presentation: usize| {
        let mut song = (*show.presentations()[presentation]).clone();
        song.groups[0].slides.rotate_left(1);
        Arc::new(song)
    };
    let moved = turned(&show, 0);
    show.put_presentation(0, moved);
    assert_eq!(show.live(), at(0, 2));
    // Another presentation's slides moving leaves it alone.
    let moved = turned(&show, 1);
    show.put_presentation(1, moved);
    assert_eq!(show.live(), at(0, 2));
}

#[test]
fn preceding_is_the_slide_previous_would_show_and_none_at_the_start() {
    let mut s = show();
    assert_eq!(s.preceding(), None, "nothing shown yet");
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    assert_eq!(s.preceding(), at(0, 1));
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    assert_eq!(s.preceding(), None, "the start of the song");
    s.apply(Command::ClearAll);
    assert_eq!(s.preceding(), None, "still the start after a clear");
}

#[test]
fn the_show_after_a_step_is_what_the_step_makes_and_the_show_itself_stays() {
    let state =
        |s: &Show| (s.live(), s.position(), s.build_step(), s.words_hidden(), s.live_slide().map(|(_, on)| on.id));
    let to = |step| Command::GoToStep { presentation: 0, step };
    // Nothing shown yet, on a slide, its words hidden, and cleared: each step from there.
    for so_far in [&[][..], &[to(1)], &[to(1), Command::HideWords], &[to(1), Command::ClearAll]] {
        for step in [Command::Next, Command::Previous, Command::GoToStep { presentation: 1, step: 0 }] {
            let mut s = show();
            for command in so_far {
                s.apply(*command);
            }
            let before = state(&s);
            let after = state(&s.after(step));
            assert_eq!(state(&s), before, "{so_far:?}, {step:?}: nothing is changed");
            s.apply(step);
            assert_eq!(after, state(&s), "{so_far:?}, {step:?}");
        }
    }
}

#[test]
fn next_on_screen_says_what_next_puts_on_screen() {
    // Each time, what it says before Next is pressed is what Next then puts on screen (or
    // nothing, when Next puts no new slide on).
    fn check(s: &mut Show, expected: Option<SlideRef>, why: &str) {
        let said = s.next_on_screen();
        assert_eq!(said, expected, "{why}");
        let changes = s.apply(Command::Next);
        assert_eq!(changes.slides.then(|| s.live()).flatten(), said, "{why}: what Next did");
    }
    // Nothing shown yet: the selected song's first slide.
    let mut s = show();
    s.apply(Command::Select(1));
    check(&mut s, at(1, 0), "nothing shown yet");
    // In a song, the slide after; at its end, nothing.
    check(&mut s, at(1, 1), "the slide after");
    check(&mut s, None, "the last slide on screen");
    // Cleared part way, the slide after the one last on screen; cleared at the end, that slide
    // goes back on.
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    s.apply(Command::Clear(Layer::Slides));
    check(&mut s, at(0, 1), "cleared part way");
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    s.apply(Command::Clear(Layer::Slides));
    check(&mut s, at(0, 2), "cleared at the end");
    // Another song selected while one is on screen: Next goes on in the one on screen.
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::Select(1));
    check(&mut s, at(0, 2), "another song selected");
    // A switched-off slide is passed over.
    let mut song = parse_song_text("Off", "A\n\nB\n\nC\n");
    song.groups[0].slides[1].enabled = false;
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    check(&mut s, at(0, 2), "past a switched-off slide");
    // A song that loops goes round.
    let mut song = parse_song_text("Notices", "A\n\nB\n");
    song.loops = true;
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    check(&mut s, at(0, 0), "a song that loops");
    // A click build left: Next sets it going, and puts no slide on.
    let mut song = parse_song_text("Song", "A\n\nB\n");
    let click = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
    song.groups[0].slides[0].objects[0].build_in = Some(click);
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::Next);
    check(&mut s, None, "a build left");
    check(&mut s, at(0, 1), "then the slide after");
}

#[test]
fn previous_on_screen_says_what_previous_puts_on_screen() {
    // Each time, what it says before Previous is pressed is what Previous then puts on screen
    // (or nothing, when Previous puts no new slide on).
    fn check(s: &mut Show, expected: Option<SlideRef>, why: &str) {
        let said = s.previous_on_screen();
        assert_eq!(said, expected, "{why}");
        let changes = s.apply(Command::Previous);
        assert_eq!(changes.slides.then(|| s.live()).flatten(), said, "{why}: what Previous did");
    }
    // Nothing shown yet: nothing to go back to.
    let mut s = show();
    check(&mut s, None, "nothing shown yet");
    // In a song, the slide before; at its start, nothing.
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    check(&mut s, at(0, 1), "the slide before");
    check(&mut s, at(0, 0), "the first");
    check(&mut s, None, "the first slide on screen");
    // Cleared part way, the slide before the one last on screen; cleared at the start, that
    // slide goes back on.
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    s.apply(Command::Clear(Layer::Slides));
    check(&mut s, at(0, 1), "cleared part way");
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    s.apply(Command::Clear(Layer::Slides));
    check(&mut s, at(0, 0), "cleared at the start");
    // A switched-off slide is passed over.
    let mut song = parse_song_text("Off", "A\n\nB\n\nC\n");
    song.groups[0].slides[1].enabled = false;
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    check(&mut s, at(0, 0), "past a switched-off slide");
    // Hidden words on the first slide stay hidden, and nothing changes.
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    s.apply(Command::HideWords);
    check(&mut s, None, "the first slide, its words hidden");
    assert!(s.words_hidden());
    // A click build set going: Previous takes it back, and puts no slide on.
    let mut song = parse_song_text("Song", "A\n\nB\n");
    let click = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
    song.groups[0].slides[1].objects[0].build_in = Some(click);
    let mut s = Show::new(vec![Arc::new(song)]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::Next);
    assert_eq!(s.build_step(), 1);
    check(&mut s, None, "a build to take back");
    check(&mut s, at(0, 0), "then the slide before");
}

#[test]
fn edge_on_screen_says_what_first_and_last_put_on_screen() {
    fn check(s: &mut Show, last: bool, expected: Option<SlideRef>, why: &str) {
        let said = s.edge_on_screen(last);
        assert_eq!(said, expected, "{why}");
        let before = s.live();
        s.apply(if last { Command::Last } else { Command::First });
        assert_eq!(said.or(before), s.live(), "{why}: what it did");
    }
    let mut s = show();
    check(&mut s, false, at(0, 0), "the selected song's first");
    check(&mut s, true, at(0, 2), "its last");
    check(&mut s, true, at(0, 2), "its last again");
    s.apply(Command::Select(1));
    check(&mut s, false, at(1, 0), "another song selected");
    // Switched-off slides at either end are passed over; a song with none to show has none.
    let mut song = parse_song_text("Off", "A\n\nB\n\nC\n");
    song.groups[0].slides[0].enabled = false;
    song.groups[0].slides[2].enabled = false;
    let mut none = parse_song_text("None", "A\n");
    none.groups[0].slides[0].enabled = false;
    let mut s = Show::new(vec![Arc::new(song), Arc::new(none)]);
    check(&mut s, false, at(0, 1), "past a switched-off first");
    check(&mut s, true, at(0, 1), "past a switched-off last");
    s.apply(Command::Select(1));
    check(&mut s, false, None, "nothing to show");
}

#[test]
fn a_song_let_go_of_is_neither_chosen_nor_gone_on_in() {
    // Chosen, and last on screen: nothing is chosen, and no key puts it back.
    let mut s = show();
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::Clear(Layer::Slides));
    s.let_go_of(0);
    assert!(s.presentations().get(s.selected()).is_none());
    let none = s.selected();
    for command in [
        Command::Next,
        Command::Previous,
        Command::First,
        Command::Last,
        Command::GoTo(SlideRef { presentation: none, slide: 0 }),
        Command::GoToStep { presentation: none, step: 0 },
    ] {
        assert_eq!((s.next_on_screen(), s.apply(command).slides, s.live()), (None, false, None), "{command:?}");
    }
    assert_eq!((s.group_start(&["verse 1"]), s.hot_key_slide('A')), (None, None));
    // Another chosen: Next starts that one.
    s.apply(Command::Select(1));
    s.apply(Command::Next);
    assert_eq!(s.live(), at(1, 0));
    // Another let go of: the one on screen goes on, and the one chosen stays chosen.
    s.let_go_of(0);
    assert_eq!((s.selected(), s.live(), s.cursor()), (1, at(1, 0), at(1, 0)));
    // On screen still, it stays there.
    s.let_go_of(1);
    assert_eq!((s.live(), s.cursor()), (at(1, 0), at(1, 0)));
}

#[test]
fn two_slides_of_one_id_stay_apart_when_their_song_changes() {
    // A file made elsewhere can have the same slide twice.
    let mut song = parse_song_text("Twice", "One\n\nTwo\n\nThree\n");
    song.groups[0].slides[2].id = song.groups[0].slides[0].id;
    let mut s = Show::new(vec![Arc::new(song.clone())]);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    song.title = "Twice over".to_owned();
    s.put_presentation(0, Arc::new(song));
    assert_eq!((s.live(), s.cursor()), (at(0, 2), at(0, 2)));
}

/// Going back shows a slide as it was left, and Show Again at the click it was at; picked, or come to
/// by Next, it is at its start.
#[test]
fn a_slide_gone_back_to_is_finished_and_one_shown_again_keeps_its_click() {
    let mut song = parse_song_text("Song", "A\n\nB\n\nC\n");
    let click = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
    for slide in &mut song.groups[0].slides[..2] {
        let words = &mut slide.objects[0];
        (words.build_in, words.build_out) = (Some(click), Some(click));
    }
    let mut s = Show::new(vec![Arc::new(song)]);
    let now = |s: &Show| (s.live(), s.build_step());
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 2 }));
    s.apply(Command::Previous);
    assert_eq!(now(&s), (at(0, 1), 2), "finished");
    s.apply(Command::Previous);
    assert_eq!(now(&s), (at(0, 1), 1), "then a click at a time");
    for clear in [Command::ClearAll, Command::Clear(Layer::Slides)] {
        s.apply(clear);
        s.apply(Command::ShowAgain);
        assert_eq!(now(&s), (at(0, 1), 1), "the same click");
    }
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    assert_eq!(now(&s), (at(0, 0), 0), "picked: its start");
    s.apply(Command::Next);
    s.apply(Command::Next);
    s.apply(Command::Next);
    assert_eq!(now(&s), (at(0, 1), 0), "come to by Next: its start");
    s.apply(Command::Next);
    s.apply(Command::ClearAll);
    s.apply(Command::Previous);
    assert_eq!(now(&s), (at(0, 0), 2), "cleared, the slide before is finished too");
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::HideWords);
    let changes = s.apply(Command::ShowAll);
    assert!(changes.builds && changes.slides && !s.words_hidden());
    assert_eq!((now(&s), s.builds_left()), ((at(0, 1), 2), false), "all of it at once");
    assert_eq!(s.apply(Command::ShowAll), Changes::default(), "nothing is left to show");
    s.apply(Command::ClearAll);
    assert_eq!(s.apply(Command::ShowAll), Changes::default(), "nothing is up");
}

/// What comes after some time by itself is never passed over unseen: Next shows it first.
#[test]
fn next_shows_what_still_waits_before_it_goes_on() {
    let mut song = parse_song_text("Song", "A\n\nB\n");
    let later = sp_model::Build { delay: 1000.0, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
    let words = &mut song.groups[0].slides[0].objects[0];
    (words.build_in, words.build_out) = (Some(later), Some(later));
    let mut s = Show::new(vec![Arc::new(song)]);
    let now = |s: &Show| (s.live(), s.build_step(), s.build_finished(), s.builds_left());
    s.apply(Command::Next);
    assert_eq!(now(&s), (at(0, 0), 0, false, true));
    assert!(s.waits_until().is_some());
    for step in [(at(0, 0), 0, true, true), (at(0, 0), 1, false, true), (at(0, 0), 1, true, false)] {
        assert!(s.apply(Command::Next).builds);
        assert_eq!(now(&s), step);
    }
    assert!(s.waits_until().is_none());
    s.apply(Command::Next);
    assert_eq!(now(&s), (at(0, 1), 0, false, false));
    // Gone back to, nothing waits again; the click before is all there too.
    s.apply(Command::Previous);
    assert_eq!(now(&s), (at(0, 0), 1, true, false));
    s.apply(Command::Previous);
    assert_eq!(now(&s), (at(0, 0), 0, true, true));
    // Cleared while it waits, nothing comes; shown again, it is there.
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    s.apply(Command::ClearAll);
    assert!(s.waits_until().is_none());
    s.apply(Command::ShowAgain);
    assert_eq!(now(&s), (at(0, 0), 0, true, true));
}

/// What comes with a slide at once still waits for the slide to be fully on; and it is done, for a slide
/// that goes on by itself, only once it has stopped moving.
#[test]
fn what_comes_with_a_slide_waits_for_its_transition() {
    let mut song = parse_song_text("Song", "A\n\nB\n");
    let words = &mut song.groups[0].slides[0].objects[0];
    words.moments = vec![sp_model::Moment { click: 0, seconds: 500.0, ..moment() }, moment()];
    let mut s = Show::new(vec![Arc::new(song)]);
    let away = |s: &Show| s.live_slide().map(|(_, slide)| slide.away_in(s.build_clock())).unwrap();
    s.apply(Command::Next);
    assert!(s.waits_until().is_none(), "a cut: it comes at once");
    assert!(away(&s).is_empty() && s.moves_until().is_some() && s.next_build_change().is_some());
    s.comes_on_over(1000.0);
    assert!(s.waits_until().is_some() && s.moves_until() > s.waits_until());
    assert_eq!((away(&s), s.build_clock().since_on), (vec![0], None));
    s.apply(Command::Next);
    assert_eq!((s.build_step(), s.build_finished(), away(&s)), (0, true, vec![]), "shown before the first click");
    assert!(s.moves_until().is_none() && s.next_build_change().is_none());
    // Gone back to from another item, a slide is as it was left, also with nothing left to come.
    s.comes_on_over(0.0);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    s.apply(Command::Next);
    assert!(!s.builds_left() && s.moves_until().is_some());
    assert!(s.apply(Command::ShowAll).builds && s.build_finished());
}

fn objects_of(song: &mut Presentation) -> &mut Vec<sp_model::Object> {
    &mut song.groups[0].slides[0].objects
}

/// Everything at Once switched while a slide with clicks is up, and back: what is there stays.
#[test]
fn a_slide_set_to_come_whole_while_it_is_up_keeps_what_is_there() {
    let click = |leaves| sp_model::Moment { click: if leaves { 3 } else { 1 }, leaves, ..moment() };
    let mut song = parse_song_text("Song", "A\n\nB\n");
    let slide = &mut song.groups[0].slides[0];
    slide.objects.push(sp_model::Object::text(sp_model::Role::primary(), "second"));
    slide.objects[0].moments = vec![click(false), click(true)];
    slide.objects[1].moments = vec![sp_model::Moment { click: 2, ..moment() }];
    let mut s = Show::new(vec![Arc::new(song.clone())]);
    let up = |s: &Show| s.live_slide().map(|(_, slide)| slide.away_at(s.build_step())).unwrap();
    s.apply(Command::Next);
    s.apply(Command::Next);
    assert_eq!((s.build_step(), up(&s)), (1, vec![1]));
    s.put_presentation(0, Arc::new(song.with_all_at_once(true)));
    assert_eq!((s.build_step(), up(&s), s.build_finished()), (0, vec![], true), "all of it is there");
    assert!(s.builds_left(), "the first still leaves at a click");
    s.put_presentation(0, Arc::new(song.clone()));
    assert_eq!((s.build_step(), up(&s)), (2, vec![]), "and stays there");
    s.apply(Command::Next);
    assert_eq!((s.build_step(), up(&s)), (3, vec![0]));
    s.put_presentation(0, Arc::new(song.with_all_at_once(true)));
    assert_eq!((s.build_step(), up(&s)), (1, vec![0]), "what left stays away");
    // With the first gone before the second comes, no click of the file has both: they stay as they are.
    let objects = &mut song.groups[0].slides[0].objects;
    objects[0].moments = vec![click(false), sp_model::Moment { click: 2, ..click(true) }];
    objects[1].moments = vec![sp_model::Moment { click: 3, ..moment() }];
    let mut s = Show::new(vec![Arc::new(song.with_all_at_once(true))]);
    s.apply(Command::Next);
    assert_eq!(up(&s), vec![0; 0]);
    s.put_presentation(0, Arc::new(song.clone()));
    assert_eq!((s.build_step(), up(&s)), (0, vec![]), "both are there still");
    s.apply(Command::Next);
    assert_eq!(up(&s), [0], "and the first leaves");
    s.apply(Command::Next);
    s.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
    assert_eq!((s.build_step(), up(&s)), (0, vec![0, 1]), "shown anew it has its clicks");
    // Cleared and shown again, or asked for once more, it doesn't go on from a click that isn't its own.
    for back in [[Command::ClearAll, Command::ShowAgain], [Command::GoTo(SlideRef { presentation: 0, slide: 0 }); 2]] {
        // After no click no click of the file has both, so it starts anew; after one its third has just the second.
        for (clicks, then) in [(0, (0, vec![0, 1])), (1, (3, vec![0]))] {
            let mut s = Show::new(vec![Arc::new(song.with_all_at_once(true))]);
            (0..=clicks).for_each(|_| _ = s.apply(Command::Next));
            s.put_presentation(0, Arc::new(song.clone()));
            back.into_iter().for_each(|command| _ = s.apply(command));
            assert_eq!((s.build_step(), up(&s)), then, "after {clicks}, {back:?}");
            // Switched while it is off the screens.
            let mut s = Show::new(vec![Arc::new(song.with_all_at_once(true))]);
            (0..=clicks).for_each(|_| _ = s.apply(Command::Next));
            s.apply(Command::ClearAll);
            s.put_presentation(0, Arc::new(song.clone()));
            s.apply(Command::ShowAgain);
            assert_eq!((s.build_step(), up(&s)), then, "after {clicks}, switched while off");
        }
    }
    // Switched while an edit waits: an edit with Live Edit on then shows, and what is there stays.
    objects_of(&mut song)[1].moments = vec![sp_model::Moment { click: 2, ..moment() }];
    objects_of(&mut song)[0].moments = vec![click(false)];
    let mut s = Show::new(vec![Arc::new(song.with_all_at_once(true))]);
    s.apply(Command::Next);
    s.edit_presentation(0, Arc::new(song.clone()), false);
    assert_eq!(up(&s), vec![0; 0], "as it was");
    objects_of(&mut song)[1].set_text("edited");
    s.edit_presentation(0, Arc::new(song), true);
    let (_, slide) = s.live_slide().unwrap();
    assert_eq!((slide.objects[1].as_text(), up(&s)), (Some("edited"), vec![]), "both still there");
}

fn moment() -> sp_model::Moment {
    sp_model::Moment {
        click: 1,
        leaves: false,
        part: sp_model::MomentPart::Whole,
        effect: sp_model::BuildEffect::Dissolve,
        direction: sp_model::Direction::default(),
        seconds: 0.5,
        after: 0.0,
    }
}
