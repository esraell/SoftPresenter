//! The fonts chosen last in the Font menu (the inspector's Text tab, in every editor: a song's
//! slides, a theme, a stage layout), kept with the settings (`Prefs::recent_fonts`): the newest
//! first, at most [`KEEP`], each once. The menu shows them at its top, above a line, as
//! [`installed_now`] finds them among the fonts installed on this computer; one that has gone
//! since isn't shown, but is kept, in case it comes back.

/// How many fonts chosen last are kept.
pub const KEEP: usize = 8;

/// The Font menu's two lists: the families installed on this computer, and those chosen last,
/// which a choice goes to the top of.
pub struct FontLists<'a> {
    pub installed: &'a [String],
    pub recent: &'a mut Vec<String>,
}

/// Notes that `font` was chosen: it goes to the top of `recent`, which keeps at most [`KEEP`]
/// fonts, each once.
pub fn chosen(recent: &mut Vec<String>, font: &str) {
    recent.retain(|have| have.as_str() != font);
    recent.insert(0, font.to_owned());
    recent.truncate(KEEP);
}

/// The fonts chosen last that the computer has now, the newest first, each as `installed`
/// spells it (the spelling the menu shows and a choice keeps). One that has gone is left out,
/// and stays kept for when it comes back.
pub fn installed_now<'a>(recent: &[String], installed: &'a [String]) -> Vec<&'a String> {
    recent.iter().filter_map(|name| in_list(name, installed)).collect()
}

/// Where `installed` has the font `name`: by its own spelling, else by one that differs only in
/// case, as a font a slide names is told installed (`sp_model::missing_fonts`).
fn in_list<'a>(name: &str, installed: &'a [String]) -> Option<&'a String> {
    let same = installed.iter().find(|have| have.as_str() == name);
    same.or_else(|| installed.iter().find(|have| have.eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().copied().map(str::to_owned).collect()
    }

    /// What the Font menu would list of `recent` on a computer with `installed`.
    fn shown<'a>(recent: &[String], installed: &'a [String]) -> Vec<&'a str> {
        installed_now(recent, installed).iter().map(|name| name.as_str()).collect()
    }

    #[test]
    fn a_chosen_font_goes_to_the_top_and_is_kept_once() {
        let mut recent = Vec::new();
        for font in ["Arial", "Georgia", "Verdana"] {
            chosen(&mut recent, font);
        }
        assert_eq!(recent, list(&["Verdana", "Georgia", "Arial"]), "the newest first");
        // Choosing one already kept moves it to the top; it is never kept twice.
        chosen(&mut recent, "Georgia");
        assert_eq!(recent, list(&["Georgia", "Verdana", "Arial"]));
        chosen(&mut recent, "Georgia");
        assert_eq!(recent, list(&["Georgia", "Verdana", "Arial"]));
    }

    #[test]
    fn at_most_eight_are_kept_and_the_one_chosen_longest_ago_leaves() {
        let mut recent = Vec::new();
        for font in ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"] {
            chosen(&mut recent, font);
        }
        assert_eq!(recent.len(), KEEP, "eight at most");
        assert_eq!(recent, list(&["J", "I", "H", "G", "F", "E", "D", "C"]), "the first two chosen have left");
        // One still kept, chosen again, moves up without pushing another out.
        chosen(&mut recent, "D");
        assert_eq!(recent, list(&["D", "J", "I", "H", "G", "F", "E", "C"]));
        // A full list, given a new font, lets go of the one chosen longest ago.
        chosen(&mut recent, "K");
        assert_eq!(recent, list(&["K", "D", "J", "I", "H", "G", "F", "E"]));
    }

    #[test]
    fn a_font_no_longer_installed_is_not_shown_but_stays_kept() {
        let recent = list(&["Gone", "Arial", "Old Face"]);
        let on_this_computer = list(&["Arial", "old face", "Verdana"]);
        let names = shown(&recent, &on_this_computer);
        assert_eq!(names, ["Arial", "old face"], "the newest first, as the computer spells each");
        // Nothing kept is dropped: a font that comes back is among them again.
        assert_eq!(recent, list(&["Gone", "Arial", "Old Face"]));
        let with_both_spellings = list(&["Arial", "Old Face", "old face"]);
        let names = shown(&recent, &with_both_spellings);
        assert_eq!(names, ["Arial", "Old Face"], "its own spelling first, when it is there");
    }
}
