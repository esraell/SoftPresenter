//! The theme and version rows on plan and apply (`commands::perform`): `theme main|duplicate|
//! rename|delete|box|template …` with the Theme Editor's keys over a theme's templates, and
//! `version add|rename|remove|use|off|keep …`.
//!
//! Each plan reads its words as their handler always did, with the same refusals in the same
//! order, works out the themes as they would be, and changes nothing. A change to a theme reaches
//! every song drawn with it, so the plan says how many there are, and what the screens do: a
//! change made with `theme box` or `theme template … for=` shows at once, one made as the Theme
//! Editor makes it shows from the next slide shown. Carrying it out puts the plan's own themes in
//! place through the steps the window uses (`App::versions_saved`, `App::handle_themes`), with
//! the reply the command always gave; it is refused (`changed`) once any theme, or which is the
//! main one, isn't as it was found.
//!
//! `version use|off|keep` are live moves: their plans find the version, or the one on, and no
//! more, and carrying them out is the switch's own step (`App::version_ask`).

use serde_json::{Value, json};
use sp_engine::Show;
use sp_model::{Role, Theme, Uuid, Version};

use super::ids::find;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::props::{as_found, gone_stale};
use super::resolve::Parsed;
use crate::control::Reply;
use crate::control::revs::{playlists_changed, rev_of, themes_changed};
use crate::home::{HomeState, ThemeRequest};
use crate::i18n::{t, tf, tn};
use crate::removed::Removed;
use crate::theme_cli::{template_usage, template_verb, template_words};
use crate::versions::{Ask, KEEP_USAGE, Made, made, named, split_at};

/// The theme and version rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// What a theme plan reads besides its words.
pub(crate) struct View<'a> {
    pub themes: &'a [Theme],
    /// The main theme's place among them.
    pub main: usize,
    pub show: &'a Show,
    /// None before the app is ready.
    pub state: Option<&'a HomeState>,
    /// Whether a presentation is one the app made itself, not a song (`App::app_made`).
    pub app_made: &'a dyn Fn(usize) -> bool,
    /// Whether the screens keep a theme as it was until the next slide is shown.
    pub held: &'a dyn Fn(Uuid) -> bool,
}

/// A theme or version row's plan: what it does, said for a person and for a program, and the
/// themes it was found among.
#[derive(Clone, Debug)]
pub struct Planned {
    act: Act,
    /// What it does in a word (`does`), in words, and its details for a program.
    does: &'static str,
    says: String,
    details: Value,
    /// The theme it acts on, by its place among those found.
    theme: Option<usize>,
    reach: Option<Reach>,
    /// The themes as they were found and the main one's place, for a change to them; none are
    /// kept for a live move.
    among: Vec<Theme>,
    main: usize,
}

/// What a change to how a theme looks reaches.
#[derive(Clone, Copy, Debug)]
struct Reach {
    /// The songs drawn with the theme.
    songs: usize,
    /// What the screens do, while a slide drawn with it is on them.
    screens: Option<Screens>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screens {
    /// They show the change at once.
    Now,
    /// They show it from the next slide shown.
    WhenShown,
}

/// What a theme or version row does, all of it found. Places are from 0.
#[derive(Clone, Debug)]
enum Act {
    /// Nothing to change: what it answers.
    Nothing(String),
    Main {
        at: usize,
    },
    Duplicate {
        at: usize,
        name: String,
    },
    Delete {
        at: usize,
        yes: bool,
    },
    /// A theme changed, saved and shown at once.
    Shown {
        at: usize,
        after: Box<Theme>,
        said: String,
    },
    /// A theme's templates changed as the Theme Editor changes them.
    Templates(Box<Templates>),
    /// A theme's version made, renamed or taken out, or given a copy of a template (`copy_to`:
    /// the theme and the version, whose templates the reply lists).
    Version {
        made: Box<Made>,
        copy_to: Option<(usize, Uuid)>,
    },
    /// The screens shown in a version, or in the usual look.
    Use {
        version: Option<Version>,
        keep: bool,
    },
    /// The version on kept after its item, or not.
    Keep {
        version: Version,
        keep: bool,
    },
}

/// One of a theme's sets of templates changed: the usual ones (`set` `None`), or a version's.
#[derive(Clone, Debug)]
struct Templates {
    at: usize,
    set: Option<Uuid>,
    after: Theme,
    /// The template taken out, for undo.
    removed: Option<Removed>,
    /// Where the template changed now is; `None` for one deleted.
    place: Option<usize>,
    /// Whether it can change what a slide on screen looks like: a rename can't.
    looks: bool,
    said: String,
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        let mut said = self.says.clone();
        if let Some(reach) = self.reach {
            said.push(' ');
            let songs = reach.songs as u64;
            said.push_str(&if matches!(self.act, Act::Main { .. }) {
                tn("control.plan.theme.songs_go", songs, "{n} song goes to it.", "{n} songs go to it.", &[])
            } else {
                tn(
                    "control.plan.theme.songs",
                    songs,
                    "{n} song is drawn with the theme.",
                    "{n} songs are drawn with the theme.",
                    &[],
                )
            });
            if let Some(screens) = reach.screens {
                said.push(' ');
                said.push_str(match screens {
                    Screens::Now => t(
                        "control.plan.theme.screens_now",
                        "This reaches the slide on the screens: a change to how it looks shows at once.",
                    ),
                    Screens::WhenShown => t(
                        "control.plan.theme.screens_when_shown",
                        "This reaches the slide on the screens: a change to how it looks shows from the next slide \
                         shown.",
                    ),
                });
            }
        }
        said
    }

    /// The same for a program: what it does (`does`), the theme it acts on (its id, name, number
    /// from 1 and revision as found), details of the change, and for a change to how a theme
    /// looks the number of songs drawn with it (`songs`) and what the screens do (`on_screen`:
    /// `now`, `when_shown`, or null).
    pub fn data(&self) -> Value {
        let mut data = self.details.clone();
        data["does"] = json!(self.does);
        if let Some((at, theme)) = self.theme.and_then(|at| Some((at, self.among.get(at)?))) {
            data["theme"] =
                json!({"id": theme.id.to_string(), "name": theme.name, "number": at + 1, "rev": rev_of(theme)});
        }
        if let Some(reach) = self.reach {
            data["songs"] = json!(reach.songs);
            data["on_screen"] = json!(reach.screens.map(|screens| match screens {
                Screens::Now => "now",
                Screens::WhenShown => "when_shown",
            }));
        }
        data
    }

    /// The themes as they would be, for a change to them.
    fn after(&self) -> Vec<Theme> {
        let mut themes = self.among.clone();
        match &self.act {
            Act::Shown { at, after, .. } => themes[*at] = (**after).clone(),
            Act::Templates(change) => themes[change.at] = change.after.clone(),
            Act::Version { made, .. } => {
                for (at, theme) in &made.themes {
                    themes[*at] = theme.clone();
                }
            }
            Act::Delete { at, .. } => {
                themes.remove(*at);
            }
            _ => {}
        }
        themes
    }

    /// What it would make, change or remove, as the real call's reply names it in
    /// `data.changed`: each playlist with an item set to a version that goes with its last theme,
    /// then the themes, with the revisions they would have. A theme's copy gets its id only as it
    /// is made, and a template or version made its own, so the first is named without its id and
    /// each without the theme's revision, which only the real call knows.
    pub(crate) fn changed(&self, state: Option<&HomeState>) -> Vec<Value> {
        if let Act::Duplicate { name, .. } = &self.act {
            return vec![json!({"kind": "theme", "name": name})];
        }
        let after = self.after();
        let mut changed = Vec::new();
        let versions = sp_model::all_versions(&after);
        let have = |id: Uuid| versions.iter().any(|version| version.id == id);
        if let Some(state) = state
            && sp_model::all_versions(&self.among).iter().any(|version| !have(version.id))
        {
            let mut services = state.services.clone();
            crate::versions::forget_in_playlists(&mut services, have);
            changed.extend(playlists_changed(&state.services.list, &services.list));
        }
        for mut theme in themes_changed(&self.among, &after) {
            let id = theme["id"].as_str().and_then(|id| Uuid::parse_str(id).ok());
            let named = |themes: &[Theme]| themes.iter().find(|theme| Some(theme.id) == id).cloned();
            if let (Some(was), Some(now), Some(fields)) = (named(&self.among), named(&after), theme.as_object_mut())
                && makes(&was, &now)
            {
                fields.remove("rev");
            }
            changed.push(theme);
        }
        changed
    }
}

/// Whether a theme as changed has a template or a version it hadn't: one made, with an id of its
/// own made as it is.
fn makes(was: &Theme, now: &Theme) -> bool {
    let ids = |theme: &Theme| {
        let versions = theme.versions.iter().flat_map(|version| {
            std::iter::once(version.id).chain(version.templates.iter().map(|template| template.id))
        });
        theme.templates.iter().map(|template| template.id).chain(versions).collect::<std::collections::HashSet<_>>()
    };
    !ids(now).is_subset(&ids(was))
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    with_view(app, |view| plan_on(view, &parsed.words))
        .map(|planned| Plan { id: parsed.spec.id, step: Step::Theme(planned) })
        .map_err(|text| Refusal::of(text, parsed.spec.words[0]))
}

fn with_view<T>(app: &crate::App, read: impl FnOnce(&View) -> T) -> T {
    read(&View {
        themes: &app.themes,
        main: app.songs_theme,
        show: &app.show,
        state: app.running.as_ref().map(|running| &running.home_state),
        app_made: &|at| app.app_made(at),
        held: &|theme| app.themes_on_screen.contains_key(&theme),
    })
}

/// The plan of a theme or version row's words, with the app as `view` has it. Each refusal is the
/// handler's, in its order.
pub(crate) fn plan_on(view: &View, words: &[String]) -> Result<Planned, String> {
    let word = |at: usize| words.get(at).map(|word| word.to_lowercase()).unwrap_or_default();
    let rest = words.get(2..).unwrap_or_default();
    let planned = match (word(0).as_str(), word(1).as_str()) {
        ("version", verb) => version_row(view, verb, words),
        (_, "main") => main(view, rest),
        (_, "duplicate") => duplicate(view, rest),
        (_, "rename") => rename(view, rest),
        (_, "delete") => delete(view, rest),
        (_, "box") => template_box(view, rest),
        (_, "template") => match template_verb(words) {
            Some(verb) => templates(view, verb, rest.get(1..).unwrap_or_default()),
            None => used_for(view, rest),
        },
        (_, other) => Err(format!("{other} isn't a theme change.")),
    }?;
    if let Some(state) = view.state {
        leaves_open(&planned, state)?;
    }
    Ok(planned)
}

impl View<'_> {
    /// A theme by its name, number or id.
    fn theme(&self, typed: &str) -> Result<usize, String> {
        let names: Vec<String> = self.themes.iter().map(|theme| theme.name.clone()).collect();
        let ids: Vec<Uuid> = self.themes.iter().map(|theme| theme.id).collect();
        find("theme", &names, &ids, typed)
    }

    /// The place of the theme a presentation is drawn with: its own while there is such a theme,
    /// else the main one; `None` for one drawn with none (blank).
    fn drawn_with(&self, own: Option<Uuid>) -> Option<usize> {
        match own {
            Some(crate::theme_store::BLANK_THEME_ID) => None,
            Some(id) => Some(self.themes.iter().position(|theme| theme.id == id).unwrap_or(self.main)),
            None => Some(self.main),
        }
    }

    /// The songs drawn with the theme at `at`.
    fn songs(&self, at: usize) -> usize {
        let removed = |song: &usize| self.state.is_some_and(|state| state.removed_songs.contains(song));
        (0..self.show.presentations().len())
            .filter(|song| !(self.app_made)(*song) && !removed(song))
            .filter(|song| self.drawn_with(self.show.presentations()[*song].theme) == Some(at))
            .count()
    }

    /// Whether a slide on the screens is drawn with one of the sets of templates of the theme at
    /// `at`: the usual ones, or a version's while it is on.
    fn on_screens(&self, at: usize, set: Option<Uuid>) -> bool {
        let Some(live) = self.show.live() else { return false };
        let own = self.show.presentations().get(live.presentation).and_then(|song| song.theme);
        let theme = &self.themes[at];
        let screens = self.state.map(|state| state.screens.as_slice()).unwrap_or_default();
        let on_one = screens
            .iter()
            .any(|screen| screen.kind == crate::screens::Kind::Audience && screen.theme == Some(theme.id));
        let version = self.state.and_then(|state| state.version_switch.version()).filter(|id| theme.has_version(*id));
        version == set && (on_one || self.drawn_with(own) == Some(at))
    }

    /// What a change to how the theme at `at` looks reaches, put at once or as the Theme Editor
    /// puts it.
    fn reach(&self, at: usize, set: Option<Uuid>, at_once: bool) -> Reach {
        let shown = if at_once && !(self.held)(self.themes[at].id) { Screens::Now } else { Screens::WhenShown };
        Reach { songs: self.songs(at), screens: self.on_screens(at, set).then_some(shown) }
    }

    /// Whether the Theme Editor is open: the screens then stay as they are.
    fn editing(&self) -> bool {
        self.state.is_some_and(|state| state.theme_edit.is_some())
    }

    fn planned(&self, does: &'static str, act: Act, says: String) -> Planned {
        Planned {
            act,
            does,
            says,
            details: json!({}),
            theme: None,
            reach: None,
            among: self.themes.to_vec(),
            main: self.main,
        }
    }

    /// A live move's plan, which keeps no themes.
    fn live(&self, does: &'static str, act: Act, says: String) -> Planned {
        Planned { act, does, says, details: json!({}), theme: None, reach: None, among: Vec::new(), main: self.main }
    }
}

/// `theme main THEME`.
fn main(view: &View, words: &[String]) -> Result<Planned, String> {
    let at = view.theme(&words.join(" "))?;
    let name = &view.themes[at].name;
    if at == view.main {
        let says = tf(
            "control.plan.theme.main_already",
            "{theme} is the main theme already: nothing changes.",
            &[("theme", name)],
        );
        let act = Act::Nothing(format!("{name} is the main theme already."));
        return Ok(Planned { theme: Some(at), ..view.planned("main", act, says) });
    }
    // The songs that set no theme of their own go from the one to the other; so do Bible slides.
    let following =
        |song: Option<Uuid>| song != Some(view.themes[view.main].id) && view.drawn_with(song) == Some(view.main);
    let presentations = view.show.presentations();
    let removed = |song: &usize| view.state.is_some_and(|state| state.removed_songs.contains(song));
    let songs = (0..presentations.len())
        .filter(|song| !(view.app_made)(*song) && !removed(song) && following(presentations[*song].theme))
        .count();
    let on_screens = view
        .show
        .live()
        .and_then(|live| presentations.get(live.presentation))
        .is_some_and(|song| following(song.theme));
    let screens = on_screens.then_some(if view.editing() { Screens::WhenShown } else { Screens::Now });
    let says = tf(
        "control.plan.theme.main",
        "Make {theme} the main theme, for Bible slides and the songs that set none of their own.",
        &[("theme", name)],
    );
    let was = json!({"was": view.themes[view.main].name});
    let reach = Some(Reach { songs, screens });
    Ok(Planned { theme: Some(at), reach, details: was, ..view.planned("main", Act::Main { at }, says) })
}

/// `theme duplicate THEME [as NAME]`.
fn duplicate(view: &View, words: &[String]) -> Result<Planned, String> {
    let (from, as_name) = match words.iter().rposition(|word| word.eq_ignore_ascii_case("as")) {
        Some(at) if at + 1 < words.len() => (words[..at].join(" "), Some(words[at + 1..].join(" "))),
        _ => (words.join(" "), None),
    };
    let at = view.theme(&from)?;
    let was = &view.themes[at].name;
    let base = as_name.unwrap_or_else(|| format!("{was} copy"));
    let taken = |name: &String| view.themes.iter().any(|theme| theme.name == *name);
    let name = std::iter::once(base.clone())
        .chain((2..).map(|n: u32| format!("{base} {n}")))
        .find(|name| !taken(name))
        .unwrap_or_default();
    let says = tf(
        "control.plan.theme.duplicate",
        "Make a copy of the theme {theme}, called {name}.",
        &[("theme", was), ("name", &name)],
    );
    let details = json!({"name": name});
    Ok(Planned { theme: Some(at), details, ..view.planned("duplicate", Act::Duplicate { at, name }, says) })
}

/// `theme rename THEME to NAME`.
fn rename(view: &View, words: &[String]) -> Result<Planned, String> {
    let (from, to) = match words.iter().rposition(|word| word.eq_ignore_ascii_case("to")) {
        Some(at) if at + 1 < words.len() => (words[..at].join(" "), words[at + 1..].join(" ")),
        _ => return Err("theme rename THEME to NAME".to_owned()),
    };
    let (at, to) = (view.theme(&from)?, to.trim());
    let taken = view.themes.iter().enumerate().any(|(have, theme)| have != at && theme.name.eq_ignore_ascii_case(to));
    if taken {
        return Err(format!("There is a theme called {to} already."));
    }
    let was = &view.themes[at];
    let says =
        tf("control.plan.theme.rename", "Rename the theme {theme} to {name}.", &[("theme", &was.name), ("name", to)]);
    let said = format!("Renamed the theme {} to {to}.", was.name);
    let after = Box::new(Theme { name: to.to_owned(), ..was.clone() });
    let act = Act::Shown { at, after, said };
    Ok(Planned { theme: Some(at), details: json!({"name": to}), ..view.planned("rename", act, says) })
}

/// `theme delete THEME --yes`. Without `--yes` its plan still says what it would do; carried out,
/// it asks for it.
fn delete(view: &View, words: &[String]) -> Result<Planned, String> {
    let yes = words.iter().any(|word| word == "--yes");
    let typed: Vec<String> = words.iter().filter(|word| *word != "--yes").cloned().collect();
    let at = view.theme(&typed.join(" "))?;
    let theme = &view.themes[at];
    if theme.id.is_nil() {
        return Err("The Built-in theme stays; it can be changed but not deleted.".to_owned());
    }
    // The main theme may go, as the window's Delete lets it: presentations and Bible slides use
    // the built-in theme instead, as its question says.
    let is_main = at == view.main;
    let after = if is_main {
        t(
            "control.plan.theme.delete_main",
            "It is the main theme: songs and Bible slides use the built-in theme instead.",
        )
    } else {
        t("control.plan.theme.delete_songs", "Songs that use it go back to the main theme.")
    };
    let says = tf("control.plan.theme.delete", "Delete the theme {theme} for good.", &[("theme", &theme.name)]);
    let mut reach = view.reach(at, view.state.and_then(|state| state.version_switch.version()), true);
    if reach.screens.is_none() {
        reach.screens = view.on_screens(at, None).then_some(Screens::Now);
    }
    if view.editing() && reach.screens.is_some() {
        reach.screens = Some(Screens::WhenShown);
    }
    let act = Act::Delete { at, yes };
    Ok(Planned {
        theme: Some(at),
        reach: Some(reach),
        details: json!({"yes": yes, "main": is_main}),
        ..view.planned("delete", act, format!("{says} {after}"))
    })
}

/// The template of the theme at `at` a name (or number) stands for.
pub(crate) fn template_of(themes: &[Theme], at: usize, typed: &str) -> Result<usize, String> {
    let names: Vec<String> = themes[at].templates.iter().map(|template| template.name.clone()).collect();
    let ids: Vec<Uuid> = themes[at].templates.iter().map(|template| template.id).collect();
    find("template", &names, &ids, typed)
        .map_err(|problem| format!("{problem} {} has: {}.", themes[at].name, names.join(", ")))
}

/// `theme box THEME TEMPLATE BOX key=value…`: a template box's look (the `slide style` keys) and
/// place (x= y= w= h=). Theme, template and box are each one word, or quoted.
fn template_box(view: &View, words: &[String]) -> Result<Planned, String> {
    let usage =
        "theme box THEME TEMPLATE BOX key=value…   (quote names with spaces; keys as slide style, and x= y= w= h=)";
    let [theme, template, which, settings @ ..] = words else { return Err(usage.to_owned()) };
    if settings.is_empty() {
        return Err(usage.to_owned());
    }
    let at = view.theme(theme)?;
    let place = template_of(view.themes, at, template)?;
    let mut after = Box::new(view.themes[at].clone());
    let changed = &mut after.templates[place];
    let template = changed.name.clone();
    let labels: Vec<String> =
        changed.boxes.iter().map(|look| look.name.clone().unwrap_or_else(|| look.role.label())).collect();
    let which = labels
        .iter()
        .position(|label| label.eq_ignore_ascii_case(which))
        .or_else(|| changed.boxes.iter().position(|look| look.role == Role(which.to_lowercase())))
        .map_or_else(|| crate::control::find("box", &labels, which), Ok)
        .map_err(|problem| format!("{problem} The template's boxes: {}.", labels.join(", ")))?;
    let (frame, look): (Vec<String>, Vec<String>) = settings.iter().cloned().partition(|setting| {
        matches!(
            setting.split('=').next().unwrap_or("").to_lowercase().as_str(),
            "x" | "y" | "w" | "h" | "width" | "height"
        )
    });
    let kept = &mut changed.boxes[which];
    let mut said = Vec::new();
    if !look.is_empty() {
        let mut style = sp_model::TextStyle::default();
        said = crate::slide_cli::apply_settings(&mut style, &look)?;
        let rect = kept.rect;
        *kept = style.over(kept);
        kept.rect = rect;
    }
    if !frame.is_empty() {
        kept.rect = crate::slide_cli::set_frame(kept.rect, &frame)?;
        said.push(format!("at x={:.0} y={:.0} w={:.0} h={:.0}", kept.rect.x, kept.rect.y, kept.rect.w, kept.rect.h));
    }
    let (theme, settings, which) = (view.themes[at].name.clone(), said.join(", "), labels[which].clone());
    let says = tf(
        "control.plan.theme.box",
        "Change the box {box} of the template {template} in the theme {theme}: {settings}.",
        &[("box", &which), ("template", &template), ("theme", &theme), ("settings", &settings)],
    );
    let said = format!("{theme}, {template}, {which}: {settings}.");
    let details = json!({"template": template, "box": which, "sets": settings});
    let reach = Some(view.reach(at, None, true));
    Ok(Planned { theme: Some(at), reach, details, ..view.planned("box", Act::Shown { at, after, said }, says) })
}

/// `theme template THEME TEMPLATE for=songs|bible|both|none`: what a template is for.
fn used_for(view: &View, words: &[String]) -> Result<Planned, String> {
    let usage = "theme template THEME TEMPLATE for=songs|bible|both|none";
    let [theme, template, setting] = words else { return Err(usage.to_owned()) };
    let at = view.theme(theme)?;
    let place = template_of(view.themes, at, template)?;
    let wanted = setting.strip_prefix("for=").ok_or(usage)?.to_lowercase();
    let (songs, bible) = match wanted.as_str() {
        "songs" => (true, false),
        "bible" => (false, true),
        "both" => (true, true),
        "none" | "neither" => (false, false),
        _ => return Err(usage.to_owned()),
    };
    let mut after = Box::new(view.themes[at].clone());
    after.templates[place].songs = songs;
    if bible {
        // One template of a theme is the one Bible slides use.
        after.set_bible_template(place);
    } else {
        after.templates[place].bible = false;
    }
    let name = after.templates[place].name.clone();
    let named = &[("template", name.as_str()), ("theme", view.themes[at].name.as_str())];
    let says = match (songs, bible) {
        (true, false) => {
            tf("control.plan.theme.for_songs", "Use the template {template} of the theme {theme} for songs.", named)
        }
        (false, true) => tf(
            "control.plan.theme.for_bible",
            "Use the template {template} of the theme {theme} for Bible slides.",
            named,
        ),
        (true, true) => tf(
            "control.plan.theme.for_both",
            "Use the template {template} of the theme {theme} for songs and Bible slides.",
            named,
        ),
        (false, false) => tf(
            "control.plan.theme.for_none",
            "Use the template {template} of the theme {theme} only where it is chosen by hand.",
            named,
        ),
    };
    let said = format!("{}, {name}: for {wanted}.", view.themes[at].name);
    let details = json!({"template": name, "songs_use": songs, "bible_uses": bible});
    let reach = Some(view.reach(at, None, true));
    Ok(Planned {
        theme: Some(at),
        reach,
        details,
        ..view.planned("template_for", Act::Shown { at, after, said }, says)
    })
}

/// One of a theme's versions, by its name (or number among the theme's).
fn version_in(theme: &Theme, typed: &str) -> Result<Version, String> {
    let versions: Vec<&sp_model::ThemeVersion> =
        theme.versions.iter().filter(|version| !version.templates.is_empty()).collect();
    let name = &theme.name;
    if versions.is_empty() {
        return Err(format!("{name} has no versions (version add NAME to THEME gives it one)."));
    }
    let names: Vec<String> = versions.iter().map(|version| version.name.clone()).collect();
    let ids: Vec<Uuid> = versions.iter().map(|version| version.id).collect();
    let at = find("version", &names, &ids, typed)
        .map_err(|problem| format!("{problem} {name}'s versions: {}.", names.join(", ")))?;
    Ok(Version { id: ids[at], name: names[at].clone() })
}

/// `theme template add|duplicate|delete|rename|move …`: the Theme Editor's keys over the
/// templates shown (Add, Duplicate, Delete, ↑ and ↓, a drag, Rename…), on a theme's usual
/// templates or, with `in VERSION`, a version's; and a version's Add a Copy Of (`duplicate … to
/// VERSION`). Each as the editor makes it: Delete at once, Undo putting it back; the others with
/// nothing to undo.
fn templates(view: &View, verb: &str, words: &[String]) -> Result<Planned, String> {
    // The editor asks nothing before any of these: a `--yes` is let by.
    let words: Vec<String> = words.iter().filter(|word| *word != "--yes").cloned().collect();
    let read = template_words(verb, &words)?;
    let at = view.theme(&read.theme)?;
    let was = &view.themes[at];
    let version = read.version.as_deref().map(|typed| version_in(was, typed)).transpose()?;
    let set = version.as_ref().map(|version| version.id);
    let in_version = version.as_ref().map(|version| format!(" in the version {}", version.name)).unwrap_or_default();
    // The theme as the plan names it, with the version whose templates these are.
    let place = match &version {
        Some(version) => tf(
            "control.plan.theme.in_version",
            "{theme} (the version {version})",
            &[("theme", &was.name), ("version", &version.name)],
        ),
        None => was.name.clone(),
    };
    let shown: Vec<String> = was.set(set).iter().map(|template| template.name.clone()).collect();
    let shown_ids: Vec<Uuid> = was.set(set).iter().map(|template| template.id).collect();
    let template_at = |typed: &str| {
        find("template", &shown, &shown_ids, typed)
            .map_err(|problem| format!("{problem} {}{in_version} has: {}.", was.name, shown.join(", ")))
    };
    let template = read.template.as_deref().map(template_at).transpose()?;
    // A version's Add a Copy Of, as the version's sheet makes it.
    if let (Some(to), Some(from)) = (read.to_version.as_deref(), template) {
        let to = version_in(was, to)?;
        let made = Box::new(made(view.themes, Ask::AddCopy { theme: at, version: to.id, from })?);
        let says = tf(
            "control.plan.theme.template_copy_to",
            "Put a copy of the template {template} of the theme {theme} in its version {version}.",
            &[("template", &shown[from]), ("theme", &was.name), ("version", &to.name)],
        );
        let details = json!({"template": shown[from], "version": to.name});
        let reach = Some(view.reach(at, Some(to.id), false));
        let act = Act::Version { made, copy_to: Some((at, to.id)) };
        return Ok(Planned { theme: Some(at), reach, details, ..view.planned("template_copy_to", act, says) });
    }
    let mut after = was.clone();
    let gone = || "That version is gone.".to_owned();
    let mut details = json!({"version": version.as_ref().map(|version| &version.name)});
    let mut removed = None;
    let from = template.unwrap_or_default();
    let theme = ("theme", place.as_str());
    let nothing = |says: String, said: String, details: Value| {
        Ok(Planned { theme: Some(at), details, ..view.planned("nothing", Act::Nothing(said), says) })
    };
    let (does, says, said, now) = match verb {
        "add" | "duplicate" => {
            let copy = verb == "duplicate";
            let next_to = match read.after.as_deref() {
                Some(typed) => template_at(typed)?,
                None => template.unwrap_or(shown.len().saturating_sub(1)),
            };
            let added = crate::home::add_template_to(&mut after, set, next_to, copy).ok_or_else(gone)?;
            let template = &mut after.set_mut(set).ok_or_else(gone)?[added];
            if let Some(name) = read.name.as_deref() {
                template.name = name.trim().to_owned();
            }
            let name = template.name.clone();
            details["name"] = json!(name);
            details["to"] = json!(added + 1);
            let made = if copy { "Added a copy," } else { "Added" };
            let says = if copy {
                details["template"] = json!(shown[from]);
                tf(
                    "control.plan.theme.template_duplicate",
                    "Make a copy of the template {template} in the theme {theme}, called {name}.",
                    &[("template", &shown[from]), theme, ("name", &name)],
                )
            } else {
                tf(
                    "control.plan.theme.template_add",
                    "Add the template {name} to the theme {theme}.",
                    &[("name", &name), theme],
                )
            };
            let said = format!("{made} the template {name}{in_version}, number {}.", added + 1);
            (if copy { "template_duplicate" } else { "template_add" }, says, said, Some(added))
        }
        "delete" => {
            let taken = crate::home::take_template_out(&mut after, set, from)
                .ok_or_else(|| format!("{} has one usual template, which stays: a theme needs one.", was.name))?;
            let last = matches!(&taken, Removed::Template { version: Some(_), .. });
            removed = Some(taken);
            let mut says = tf(
                "control.plan.theme.template_delete",
                "Delete the template {template} of the theme {theme}.",
                &[("template", &shown[from]), theme],
            );
            if let Some(version) = version.as_ref().filter(|_| last) {
                says.push(' ');
                says.push_str(&tf(
                    "control.plan.theme.version_goes",
                    "It is the last of the version {version}, which goes from the theme with it.",
                    &[("version", &version.name)],
                ));
            }
            details["template"] = json!(shown[from]);
            details["version_goes"] = json!(last);
            let gone = if last { " It was the version's last: the version is gone from the theme." } else { "" };
            let said = format!("Deleted the template {}{in_version}.{gone} Undo puts it back.", shown[from]);
            ("template_delete", says, said, None)
        }
        "rename" => {
            let name = read.name.as_deref().unwrap_or_default().trim().to_owned();
            let renamed = &mut after.set_mut(set).ok_or_else(gone)?[from];
            details["template"] = json!(shown[from]);
            details["name"] = json!(name);
            // A name retyped as the window shows it changes nothing (a built-in template keeps the
            // name the app gave it, shown in each language), as the editor's rename.
            if crate::theme_store::shown_name(renamed) == name {
                let says = tf(
                    "control.plan.theme.template_named_already",
                    "The template is called {name} already: nothing changes.",
                    &[("name", &name)],
                );
                return nothing(says, format!("The template is called {name} already."), details);
            }
            renamed.name.clone_from(&name);
            let says = tf(
                "control.plan.theme.template_rename",
                "Rename the template {template} of the theme {theme} to {name}.",
                &[("template", &shown[from]), theme, ("name", &name)],
            );
            let said = format!("Renamed the template {}{in_version} to {name}.", shown[from]);
            ("template_rename", says, said, Some(from))
        }
        _ => {
            let count = shown.len();
            let to = match read.place.as_deref().unwrap_or_default() {
                "up" => from.checked_sub(1),
                "down" => (from + 1 < count).then_some(from + 1),
                number => match number.parse::<usize>() {
                    Ok(n) if (1..=count).contains(&n) => Some(n - 1),
                    _ => return Err(template_usage(verb)),
                },
            };
            details["template"] = json!(shown[from]);
            details["to"] = json!(to.unwrap_or(from) + 1);
            let Some(to) = to.filter(|to| *to != from) else {
                let says = tf(
                    "control.plan.theme.template_there_already",
                    "The template {template} is number {number} already: nothing changes.",
                    &[("template", &shown[from]), ("number", &(from + 1).to_string())],
                );
                let said = format!("{} is number {} of {count} already.", shown[from], from + 1);
                return nothing(says, said, details);
            };
            let templates = after.set_mut(set).ok_or_else(gone)?;
            let moved = templates.remove(from);
            templates.insert(to, moved);
            let says = tf(
                "control.plan.theme.template_move",
                "Move the template {template} of the theme {theme} from number {from} to number {to}.",
                &[("template", &shown[from]), theme, ("from", &(from + 1).to_string()), ("to", &(to + 1).to_string())],
            );
            let said = format!("{} is number {} of {count}{in_version} now.", shown[from], to + 1);
            ("template_move", says, said, Some(to))
        }
    };
    let looks = verb != "rename";
    let reach = looks.then(|| view.reach(at, set, false));
    let act = Act::Templates(Box::new(Templates { at, set, after, removed, place: now, looks, said }));
    Ok(Planned { theme: Some(at), reach, details, ..view.planned(does, act, says) })
}

/// `version add|rename|remove|use|off|keep …`.
fn version_row(view: &View, verb: &str, args: &[String]) -> Result<Planned, String> {
    let words: Vec<String> =
        args.iter().skip(2).filter(|word| *word != "--yes" && *word != "--keep").cloned().collect();
    match verb {
        "add" => version_added(view, &words),
        "rename" => {
            let (old, new) = match split_at(&words, "to") {
                (old, Some(new)) if !old.is_empty() && !new.is_empty() => (old.join(" "), new.join(" ")),
                _ => match words.as_slice() {
                    [old, new @ ..] if !new.is_empty() => (old.clone(), new.join(" ")),
                    _ => return Err("version rename OLD NEW   (quote names with spaces)".to_owned()),
                },
            };
            let version = named(view.themes, &old)?;
            let made = made(view.themes, Ask::Rename { version: version.id, name: new.clone() })?;
            let new = new.trim();
            let says = tf(
                "control.plan.version.rename",
                "Rename the version {version} to {name}, in every theme that has it.",
                &[("version", &version.name), ("name", new)],
            );
            let themes: Vec<&str> = made.themes.iter().map(|(_, theme)| theme.name.as_str()).collect();
            let details = json!({"version": version.name, "name": new, "themes": themes});
            let act = Act::Version { made: Box::new(made), copy_to: None };
            Ok(Planned { details, ..view.planned("version_rename", act, says) })
        }
        "remove" => {
            let (name, theme) = match split_at(&words, "from") {
                (name, Some(theme)) if !name.is_empty() && !theme.is_empty() => (name.join(" "), theme.join(" ")),
                _ => return Err("version remove NAME from THEME".to_owned()),
            };
            let version = named(view.themes, &name)?;
            let at = view.theme(&theme)?;
            // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
            let made = made(view.themes, Ask::Remove { theme: at, version: version.id })?;
            let last = !view.themes.iter().enumerate().any(|(have, theme)| have != at && theme.has_version(version.id));
            let mut says = tf(
                "control.plan.version.remove",
                "Take the version {version} out of the theme {theme}.",
                &[("version", &version.name), ("theme", &view.themes[at].name)],
            );
            if last {
                says.push(' ');
                says.push_str(t(
                    "control.plan.version.remove_last",
                    "No other theme has it, so it is gone: playlist items set to it show in the usual look.",
                ));
            }
            let details = json!({"version": version.name, "last": last});
            let reach = Some(view.reach(at, Some(version.id), false));
            let act = Act::Version { made: Box::new(made), copy_to: None };
            Ok(Planned { theme: Some(at), reach, details, ..view.planned("version_remove", act, says) })
        }
        "use" => {
            let version = named(view.themes, &words.join(" "))?;
            let keep = args.iter().any(|word| word == "--keep");
            let waits = view.show.live().is_none();
            let name = &[("version", version.name.as_str())];
            let mut says = if waits {
                tf(
                    "control.plan.version.use_next",
                    "Show the next item to go on the screens in the version {version}.",
                    name,
                )
            } else {
                tf("control.plan.version.use", "Show the screens in the version {version}, at once.", name)
            };
            if keep {
                says.push(' ');
                says.push_str(t("control.plan.version.kept", "It stays on until it is switched back."));
            }
            let details = json!({"version": version.name, "keep": keep, "on_screen": (!waits).then_some("now")});
            let act = Act::Use { version: Some(version), keep };
            Ok(Planned { details, ..view.live("version_use", act, says) })
        }
        "off" | "usual" => {
            let on = view.state.is_some_and(|state| state.version_switch.version().is_some());
            let says = if on {
                t("control.plan.version.off", "Show the screens in the usual look.")
            } else {
                t("control.plan.version.off_already", "No version is on: the screens stay in the usual look.")
            };
            let now = (on && view.show.live().is_some()).then_some("now");
            let act = Act::Use { version: None, keep: false };
            Ok(Planned { details: json!({"on_screen": now}), ..view.live("version_off", act, says.to_owned()) })
        }
        "keep" => {
            let keep = match words.first().map(|word| word.to_lowercase()).as_deref() {
                Some("on") => true,
                Some("off") => false,
                _ => return Err(KEEP_USAGE.to_owned()),
            };
            let state = view.state.ok_or(t("notices.not_ready", "The app isn't ready."))?;
            let on = state.version_switch.on.ok_or(crate::versions::none_on())?;
            let name = state.versions.iter().find(|have| have.id == on.version);
            let version = Version { id: on.version, name: name.map(|have| have.name.clone()).unwrap_or_default() };
            let named = &[("version", version.name.as_str())];
            let says = if keep {
                tf("control.plan.version.keep", "Keep the version {version} on until it is switched back.", named)
            } else {
                tf(
                    "control.plan.version.keep_off",
                    "End the version {version} when the next item goes on the screens.",
                    named,
                )
            };
            let details = json!({"version": version.name, "keep": keep});
            Ok(Planned { details, ..view.live("version_keep", Act::Keep { version, keep }, says) })
        }
        other => Err(format!("{other} isn't a version change.")),
    }
}

/// `version add NAME to THEME [from TEMPLATE…]`.
fn version_added(view: &View, words: &[String]) -> Result<Planned, String> {
    let usage = "version add NAME to THEME [from TEMPLATE…]   (each template one word, or quoted)";
    let (name, rest) = match split_at(words, "to") {
        (name, Some(rest)) if !name.is_empty() && !rest.is_empty() => (name.join(" "), rest),
        _ => return Err(usage.to_owned()),
    };
    let (theme, from) = split_at(rest, "from");
    let at = view.theme(&theme.join(" "))?;
    let usual = &view.themes[at].templates;
    let from: Vec<usize> = match from {
        Some(typed) if !typed.is_empty() => {
            let names: Vec<String> = usual.iter().map(|template| template.name.clone()).collect();
            let ids: Vec<Uuid> = usual.iter().map(|template| template.id).collect();
            let found = typed.iter().map(|one| {
                find("template", &names, &ids, one)
                    .map_err(|problem| format!("{problem} {}'s templates: {}.", view.themes[at].name, names.join(", ")))
            });
            found.collect::<Result<_, _>>()?
        }
        // As the sheet starts: copies of the templates for songs.
        _ => (0..usual.len()).filter(|at| usual[*at].songs).collect(),
    };
    let made = made(view.themes, Ask::Add { theme: at, name, from })?;
    let says = tf(
        "control.plan.version.add",
        "Give the theme {theme} the version {version}, with copies of {templates}.",
        &[("theme", &view.themes[at].name), ("version", &made.version.name), ("templates", &made.copied.join(", "))],
    );
    let details = json!({"version": made.version.name, "templates": made.copied});
    // Another theme may have it on already: the slides of this one then show it too.
    let reach = Some(Reach {
        songs: view.songs(at),
        screens: view
            .state
            .is_some_and(|state| state.version_switch.version() == Some(made.version.id))
            .then(|| view.on_screens(at, None).then_some(Screens::WhenShown))
            .flatten(),
    });
    let act = Act::Version { made: Box::new(made), copy_to: None };
    Ok(Planned { theme: Some(at), reach, details, ..view.planned("version_add", act, says) })
}

/// Words of a theme or version command that fit no row on plan and apply, whose handler refuses
/// them: the same plan's refusal, or the change made if they name one after all.
pub(crate) fn without_a_row(app: &mut crate::App, words: &[String]) -> Result<Reply, String> {
    let step = Step::Theme(with_view(app, |view| plan_on(view, words))?);
    let by = app.history.by.clone();
    Ok(apply(app, Plan { id: "theme", step }, &by).unwrap_or_else(|Refusal(reply)| reply))
}

/// The refusal (`changed`) of a plan whose themes aren't as it found them; `None` while they are.
fn moved(planned: &Planned, themes: &[Theme], main: usize, on: Option<Uuid>) -> Option<Refusal> {
    let gone = |version: &Version| gone_stale(&version.name, "version");
    match &planned.act {
        Act::Use { version: None, .. } => None,
        Act::Use { version: Some(version), .. } => {
            let have = themes.iter().any(|theme| theme.has_version(version.id));
            (!have).then(|| gone(version))
        }
        Act::Keep { version, .. } => (on != Some(version.id)).then(|| gone(version)),
        act => {
            if as_found(themes, &planned.among) && main == planned.main {
                return None;
            }
            let what = match (planned.theme.and_then(|at| planned.among.get(at)), act) {
                (Some(theme), _) => theme.name.clone(),
                (None, Act::Version { made, .. }) => made.version.name.clone(),
                _ => String::new(),
            };
            Some(gone_stale(&what, "theme"))
        }
    }
}

/// Whether the change leaves what the Theme Editor has open: the refusal when its theme, its
/// template, or the box held there would go.
fn leaves_open(planned: &Planned, state: &HomeState) -> Result<(), String> {
    match &planned.act {
        Act::Delete { at, .. } => planned.among.get(*at).map_or(Ok(()), |theme| state.leaves_open_theme(theme)),
        Act::Shown { after, .. } => state.leaves_open_template(after),
        Act::Templates(change) => state.leaves_open_template(&change.after),
        Act::Version { made, .. } => made.themes.iter().try_for_each(|(_, theme)| state.leaves_open_template(theme)),
        _ => Ok(()),
    }
}

/// Why a plan isn't carried out after all: the themes changed since it was made, or what it takes
/// away was opened in the Theme Editor.
fn refused_since(planned: &Planned, themes: &[Theme], main: usize, state: Option<&HomeState>) -> Option<Refusal> {
    let on = state.and_then(|state| state.version_switch.version());
    moved(planned, themes, main, on)
        .or_else(|| leaves_open(planned, state?).err().map(|text| Refusal::of(text, "theme")))
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Theme(planned) = plan.step else {
        return Err(Refusal::of(format!("{} isn't a theme plan.", plan.id), "theme"));
    };
    let state = app.running.as_ref().map(|running| &running.home_state);
    if let Some(refused) = refused_since(&planned, &app.themes, app.songs_theme, state) {
        return Err(refused);
    }
    let named = |at: usize| planned.among.get(at).map(|theme| theme.name.clone()).unwrap_or_default();
    match planned.act {
        Act::Nothing(said) => Ok(Reply::done(said)),
        Act::Main { at } => {
            app.with_state(|state| state.theme_request = Some(ThemeRequest::UseForSongs(at)));
            app.handle_themes();
            Ok(Reply::done(format!("{} is the main theme: songs that don't set their own use it.", named(at))))
        }
        Act::Duplicate { at, name } => {
            app.themes.push(Theme { id: Uuid::new_v4(), name: name.clone(), ..app.themes[at].clone() });
            // Written by the library's writer; one that can't be is said in the notices.
            app.write_theme(app.themes.len() - 1, false);
            app.themes_changed();
            Ok(Reply::done(format!("Copied {} as {name}.", named(at))))
        }
        Act::Delete { at, yes } => {
            let main = at == planned.main;
            if !yes {
                let after = if main {
                    "it is the main theme: presentations and Bible slides will use the built-in theme instead"
                } else {
                    "songs that use it go back to the main theme"
                };
                let text = format!("This deletes the theme {} for good; {after}. Add --yes to do it.", named(at));
                return Err(Refusal::of(text, "theme"));
            }
            app.with_state(|state| state.theme_request = Some(ThemeRequest::Delete(at)));
            app.handle_themes();
            Ok(Reply::done(if main {
                format!("Deleted the theme {}; the built-in theme is the main theme now.", named(at))
            } else {
                format!("Deleted the theme {}.", named(at))
            }))
        }
        Act::Shown { at, after, said } => {
            // Another template for the main theme's Bible slides points the translations at its
            // boxes, as choosing one in Bible Options (or marking one in the Theme Editor) does.
            let bible_moved = at == planned.main && bible_template(&planned.among[at]) != bible_template(&after);
            app.themes[at] = *after;
            app.theme_saved_and_shown(at);
            if bible_moved {
                app.with_state(|state| state.bible.assign_boxes());
                app.refresh_output();
            }
            Ok(Reply::done(said))
        }
        Act::Templates(change) => Ok(templates_put(app, *change, &planned.among)),
        Act::Version { made, copy_to } => {
            // (A version added isn't opened in the Theme Editor, as the window's own is.)
            let said = app.put_made(Made { show: None, ..*made });
            Ok(match copy_to {
                Some((at, version)) => {
                    let templates = template_names(&app.themes[at], Some(version));
                    Reply::with(said, json!({"theme": named(at), "templates": templates}))
                }
                None => Reply::done(said),
            })
        }
        Act::Use { version, keep } => switched(app, Ask::Use { version: version.map(|version| version.id), keep }),
        Act::Keep { keep, .. } => switched(app, Ask::Keep(keep)),
    }
}

/// The version switch turned as the window's button turns it.
fn switched(app: &mut crate::App, ask: Ask) -> Outcome {
    app.version_ask(ask).map(Reply::done).map_err(|text| Refusal::of(text, "version"))
}

/// The template a theme's Bible slides use.
fn bible_template(theme: &Theme) -> Option<Uuid> {
    theme.templates.get(theme.bible_template_index()).map(|template| template.id)
}

/// The names of one of a theme's sets of templates, in order.
fn template_names(theme: &Theme, set: Option<Uuid>) -> Vec<String> {
    theme.set(set).iter().map(|template| template.name.clone()).collect()
}

/// A theme's templates as changed, put in place as the Theme Editor's own changes are. A Theme
/// Editor open on the theme keeps its template open; while a slide is on screen, the screens show
/// the change from the next slide shown.
fn templates_put(app: &mut crate::App, change: Templates, among: &[Theme]) -> Reply {
    let Templates { at, set, after, removed, place, looks, said } = change;
    app.themes[at] = after;
    if let Some(removed) = removed {
        app.with_state(|state| state.removed.push(removed));
    }
    let live = looks && app.show.live().is_some();
    app.versions_saved(&[at], None);
    // In the main theme, another template for Bible slides points the translations at its boxes,
    // as when one is chosen (as the editor's changes do).
    if at == app.songs_theme && bible_template(&app.themes[at]) != bible_template(&among[at]) {
        app.with_state(|state| state.bible.assign_boxes());
    }
    let mut text = said;
    if live {
        text.push_str(" A slide is on screen: the screens show the change from the next slide shown.");
    }
    let theme = &app.themes[at];
    let kept = set.filter(|id| theme.has_version(*id));
    let templates = template_names(theme, kept);
    let template = place.and_then(|place| {
        let found = theme.set(set).get(place)?;
        Some(json!({"name": found.name, "number": place + 1, "id": found.id.to_string()}))
    });
    let version =
        kept.and_then(|id| theme.versions.iter().find(|version| version.id == id)).map(|version| version.name.clone());
    Reply::with(
        text,
        json!({"theme": among[at].name, "version": version, "template": template, "templates": templates}),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sp_engine::{Command, SlideRef};

    use super::*;

    struct Bench {
        themes: Vec<Theme>,
        main: usize,
        show: Show,
        state: HomeState,
        held: Vec<Uuid>,
    }

    impl Bench {
        fn plan(&self, line: &str) -> Result<Planned, String> {
            let words: Vec<String> = line.split(' ').map(|word| word.replace('_', " ")).collect();
            let view = View {
                themes: &self.themes,
                main: self.main,
                show: &self.show,
                state: Some(&self.state),
                app_made: &|_| false,
                held: &|theme| self.held.contains(&theme),
            };
            plan_on(&view, &words)
        }

        fn planned(&self, line: &str) -> Planned {
            self.plan(line).unwrap_or_else(|refused| panic!("{line}: {refused}"))
        }
    }

    /// The main theme Built-in, and Evening, whose version Offering has a copy of its template
    /// Blank; the songs One and Two, One with the theme Evening. Nothing is on the screens.
    fn a_bench() -> Bench {
        let mut evening = Theme { id: Uuid::from_u128(5), name: "Evening".to_owned(), ..Theme::builtin() };
        evening.versions.push(sp_model::ThemeVersion {
            id: Uuid::from_u128(6),
            name: "Offering".to_owned(),
            templates: evening.templates.iter().filter(|template| template.name == "Blank").cloned().collect(),
        });
        let song = |title: &str| sp_model::parse_song_text(title, "[Verse 1]\nA\n\n[Chorus]\nB\n");
        let one = sp_model::Presentation { theme: Some(evening.id), ..song("One") };
        Bench {
            themes: vec![Theme::builtin(), evening],
            main: 0,
            show: Show::new(vec![Arc::new(one), Arc::new(song("Two"))]),
            state: HomeState::default(),
            held: Vec::new(),
        }
    }

    /// The rows that only a changed theme refuses: each plan says what it would do and leaves
    /// everything as it was; a plan whose themes changed since, or whose main theme did, is
    /// refused, and one found among the same themes isn't.
    #[test]
    fn a_theme_plan_says_what_it_would_do_and_is_refused_once_the_themes_changed() {
        let bench = a_bench();
        for (line, says, themes) in [
            (
                "theme main Evening",
                "Make Evening the main theme, for Bible slides and the songs that set none of their own. 1 song goes \
                 to it.",
                0,
            ),
            ("theme main Built-in", "Built-in is the main theme already: nothing changes.", 0),
            ("theme duplicate Evening as Evening", "Make a copy of the theme Evening, called Evening 2.", 1),
            ("theme rename Evening to Night", "Rename the theme Evening to Night.", 1),
            (
                "theme delete Evening",
                "Delete the theme Evening for good. Songs that use it go back to the main theme. 1 song is drawn \
                 with the theme.",
                1,
            ),
            (
                "theme template Evening Blank for=both",
                "Use the template Blank of the theme Evening for songs and Bible slides. 1 song is drawn with the \
                 theme.",
                1,
            ),
            (
                "theme template add Evening in Offering as Big",
                "Add the template Big to the theme Evening (the version Offering). 1 song is drawn with the theme.",
                1,
            ),
            (
                "theme template delete Evening Blank in Offering",
                "Delete the template Blank of the theme Evening (the version Offering). It is the last of the \
                 version Offering, which goes from the theme with it. 1 song is drawn with the theme.",
                1,
            ),
            (
                "theme template rename Evening Blank to Bare",
                "Rename the template Blank of the theme Evening to Bare.",
                1,
            ),
            (
                "theme template rename Evening Blank to Blank",
                "The template is called Blank already: nothing changes.",
                0,
            ),
            (
                "theme template duplicate Evening Blank to Offering",
                "Put a copy of the template Blank of the theme Evening in its version Offering. 1 song is drawn with \
                 the theme.",
                1,
            ),
            (
                "version rename Offering to Giving",
                "Rename the version Offering to Giving, in every theme that has it.",
                1,
            ),
            (
                "version remove Offering from Evening",
                "Take the version Offering out of the theme Evening. No other theme has it, so it is gone: playlist \
                 items set to it show in the usual look. 1 song is drawn with the theme.",
                1,
            ),
            (
                "version add Baptism to Built-in from Blank",
                "Give the theme Built-in the version Baptism, with copies of Blank. 1 song is drawn with the theme.",
                1,
            ),
        ] {
            let planned = bench.planned(line);
            assert_eq!(planned.words(), says, "{line}");
            assert_eq!(planned.changed(Some(&bench.state)).len(), themes, "{line}: {:?}", planned.data());
            assert!(moved(&planned, &bench.themes, bench.main, None).is_none(), "{line}: the themes are as found");
            let mut themes = bench.themes.clone();
            themes[1].name = "Dusk".to_owned();
            for (themes, main) in [(&themes, bench.main), (&bench.themes, 1)] {
                let Refusal(refused) = moved(&planned, themes, main, None).unwrap_or_else(|| panic!("{line}: stale"));
                assert_eq!(refused.code.as_deref(), Some("changed"), "{line}");
            }
        }
        assert!(bench.themes == a_bench().themes, "no plan changed a theme");
    }

    /// A change to a theme says what the screens do while a slide drawn with it is on them: one
    /// made at once shows at once, unless the screens keep the theme until the next slide; one
    /// made as the Theme Editor makes it shows from the next slide shown. A version's templates
    /// reach the screens only while the version is on, and the usual ones only while it isn't.
    #[test]
    fn a_theme_plan_says_what_the_screens_do() {
        let mut bench = a_bench();
        let on = |bench: &Bench, line: &str| bench.planned(line).data()["on_screen"].clone();
        let (at_once, edited) = ("theme template Evening Blank for=none", "theme template delete Evening Blank");
        let version = "theme template add Evening in Offering";
        assert_eq!(on(&bench, at_once), Value::Null, "nothing is on the screens");
        bench.show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 0 }));
        assert_eq!([on(&bench, at_once), on(&bench, edited)], [json!("now"), json!("when_shown")]);
        assert_eq!(on(&bench, version), Value::Null, "the version isn't on");
        bench.held.push(bench.themes[1].id);
        assert_eq!(on(&bench, at_once), json!("when_shown"), "the screens keep the theme");
        bench.state.version_switch.use_version(Some(Uuid::from_u128(6)), true, None);
        assert_eq!([on(&bench, edited), on(&bench, version)], [Value::Null, json!("when_shown")]);
        bench.show.apply(Command::GoTo(SlideRef { presentation: 1, slide: 0 }));
        assert_eq!(on(&bench, version), Value::Null, "a slide of another theme");
        assert_eq!(bench.planned("theme main Evening").data()["on_screen"], json!("now"), "it follows the main one");
    }

    /// A box with a place that isn't a number, got in some other way, holds up no change to the
    /// themes, and the one that repairs it is planned; one given in words is refused.
    #[test]
    fn a_place_that_is_no_number_does_not_hold_up_the_themes() {
        let mut bench = a_bench();
        let name = bench.themes[1].templates[0].name.replace(' ', "_");
        let place = |x: &str| format!("theme box Evening {name} 1 x={x}");
        assert_eq!(bench.plan(&place("nan")).unwrap_err(), "x is a number, not nan.");
        bench.themes[1].templates[0].boxes[0].rect.x = f32::NAN;
        for line in ["theme rename Evening to Night", &place("0")] {
            let planned = bench.planned(line);
            assert!(moved(&planned, &bench.themes, bench.main, None).is_none(), "{line}");
            let mut themes = bench.themes.clone();
            themes[0].name = "Other".to_owned();
            assert!(moved(&planned, &themes, bench.main, None).is_some(), "{line}: stale");
        }
        let repaired = bench.planned(&place("0")).after();
        assert_eq!(repaired[1].templates[0].boxes[0].rect.x, 0.0);
    }

    /// The live moves: `version use` is refused once no theme has the version, `version keep`
    /// once another is on or none, and `version off` never. They name nothing they change, and
    /// keep no copy of the themes.
    #[test]
    fn a_version_switch_plan_finds_the_version_and_no_more() {
        let mut bench = a_bench();
        let offering = Uuid::from_u128(6);
        let used = bench.planned("version use Offering --keep");
        assert_eq!(
            used.words(),
            "Show the next item to go on the screens in the version Offering. It stays on until it is switched back."
        );
        assert!(moved(&used, &bench.themes, 1, None).is_none(), "another main theme is nothing to it");
        assert!(moved(&used, &bench.themes[..1], 0, None).is_some(), "no theme has the version");
        assert_eq!(bench.plan("version keep on").unwrap_err(), crate::versions::none_on());
        assert_eq!(bench.plan("version keep perhaps").unwrap_err(), KEEP_USAGE);
        bench.state.version_switch.use_version(Some(offering), false, None);
        let kept = bench.planned("version keep on");
        assert!(moved(&kept, &bench.themes, 0, Some(offering)).is_none());
        assert!(moved(&kept, &bench.themes, 0, None).is_some(), "it is no longer on");
        let off = bench.planned("version off");
        assert!(moved(&off, &[], 0, None).is_none());
        for planned in [used, kept, off] {
            assert!(planned.among.is_empty() && planned.changed(Some(&bench.state)).is_empty(), "{planned:?}");
        }
    }

    /// The template open in the Theme Editor isn't deleted by a command, by itself, with its
    /// version or with its theme, nor by a redo of its deletion; the others are.
    #[test]
    fn the_template_open_in_the_theme_editor_is_not_deleted_by_a_command() {
        let mut bench = a_bench();
        for template in &mut bench.themes[1].versions[0].templates {
            template.id = Uuid::new_v4();
        }
        let evening = bench.themes[1].clone();
        let open = |bench: &mut Bench, version: Option<Uuid>| {
            let mut edit = crate::home::ThemeEdit::of(1, evening.clone());
            bench.state.editing = edit.show(version, 0);
            bench.state.theme_edit = Some(edit);
        };
        let refused = |bench: &Bench, line: &str| {
            let why = bench.plan(line).expect_err(line);
            assert!(
                why.ends_with(
                    "is open in the editor at the computer, so nothing was changed. Close it there, then try again."
                ),
                "{line}: {why}"
            );
        };
        let early = bench.planned("theme template delete Evening 1");
        open(&mut bench, None);
        refused(&bench, "theme template delete Evening 1");
        refused(&bench, "theme delete Evening --yes");
        let since = refused_since(&early, &bench.themes, early.main, Some(&bench.state));
        let since = since.expect("asked again as it is carried out").0;
        assert_eq!(since.code.as_deref(), Some("editing_at_computer"), "{}", since.text);
        let Act::Templates(change) = &early.act else { panic!("{early:?}") };
        let step = change.removed.as_ref().expect("a step for Undo");
        assert!(step.leaves_open(&bench.state, &bench.themes, false).is_err(), "a redo");
        for line in ["theme template delete Evening 2", "version remove Offering from Evening"] {
            assert!(bench.plan(line).is_ok(), "{line}");
        }
        open(&mut bench, Some(Uuid::from_u128(6)));
        refused(&bench, "version remove Offering from Evening");
        refused(&bench, "theme template delete Evening 1 in Offering");
        assert!(bench.plan("theme template delete Evening 1").is_ok());
        // Put away, the editor is on its way out.
        bench.state.editing = None;
        assert!(bench.plan("version remove Offering from Evening").is_ok());
    }
}
