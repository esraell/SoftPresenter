//! Which row of the catalog a command's words are. Everything made from the table starts here:
//! whether a command only reads, whether the window is drawn again, what the log shows, which
//! words are files, and who may send it.
//!
//! The words are read as the handler goes on to read them (`carried_out`), then matched to the
//! rows whose fixed words they begin with, the most words first. Where rows share their words (a
//! `song new` with a file, a `screen set` sending over NDI), the shape that tells them apart is
//! read as the handler reads it ([`tell_apart`]). Anything else is no row: a word no row has, a
//! sub-command added to a handler but not to the table, or a shape the rows of its words don't
//! tell apart. No row means refused to every page and assistant, logged, and the window drawn
//! again: nothing unknown is ever let by.

use super::catalog::{CATALOG, Param, Spec};

/// A command matched to its row: the row, and the words as its handler reads them.
#[derive(Clone, Debug)]
pub struct Parsed {
    pub spec: &'static Spec,
    /// The words as carried out (`carried_out`), as typed (case and all).
    pub words: Vec<String>,
    /// The words as they were sent, before anything was carried out.
    pub typed: Vec<String>,
    /// Who a dry run of them is for: a plan that depends on who sent it asks this first, as the
    /// app's own marks don't tell the password's page from a device's while a dry run is made.
    /// `None` when they are carried out, where those marks say (`App::asked_by`).
    pub(crate) dry_for: Option<crate::control::revs::Reader>,
}

impl Parsed {
    /// The words after the row's own, as typed.
    pub fn rest(&self) -> &[String] {
        self.words.get(self.spec.words.len()..).unwrap_or_default()
    }
}

/// Words a handler takes in place of a row's own word: in the first place (`""`), or after the
/// command's first word. Only where no row has the word itself.
const ALIASES: &[(&str, &str, &str)] = &[
    ("", "prev", "previous"),
    ("", "back", "previous"),
    ("audio", "prev", "previous"),
    ("audio", "back", "previous"),
    ("media", "prev", "previous"),
    ("media", "back", "previous"),
    ("source", "delete", "remove"),
    ("output", "delete", "remove"),
    // `view reflow` is Edit Words' old name, kept for scripts.
    ("view", "reflow", "words"),
    // `version usual` is `version off`, as its handler reads it.
    ("version", "usual", "off"),
];

/// Shorter forms a handler takes for a row's words, which the help doesn't show: each command
/// alone lists, as its `list` does.
const SHORT_FORMS: &[(&[&str], &str)] =
    &[(&["source"], "source.list"), (&["output"], "output.list"), (&["version"], "version.list")];

/// Whether a word is one a handler takes in place of a row's first word (`prev`, `back`).
pub fn is_alias(word: &str) -> bool {
    ALIASES.iter().any(|(after, alias, _)| after.is_empty() && *alias == word)
}

/// A command's words as its handler goes on to read them, where a handler takes words out before
/// it looks at the rest: `song … --library NAME …` is carried out as `song …` without that pair
/// (as many times as it is there), so `song --library X import FILE` is an import. And where it
/// reads them another way: `screen SCREEN voxlive on|off` is carried out as `screen set SCREEN
/// voxlive=on|off`, through the very function the handler uses (`screen_cli::short_form`).
pub fn carried_out(args: &[String]) -> Vec<String> {
    if let Some(set) = crate::screen_cli::short_form(args) {
        return set;
    }
    let mut args = args.to_vec();
    // `update agree yes|no` is its `on|off`, as the updater always took it.
    if let [update, agree, said] = args.as_mut_slice()
        && update.eq_ignore_ascii_case("update")
        && agree.eq_ignore_ascii_case("agree")
    {
        match said.to_lowercase().as_str() {
            "yes" => *said = "on".to_owned(),
            "no" => *said = "off".to_owned(),
            _ => {}
        }
    }
    if args.first().is_some_and(|w| w.eq_ignore_ascii_case("song")) {
        while let Some(at) = args.iter().position(|w| w == "--library") {
            let end = (at + 2).min(args.len());
            args.drain(at..end);
        }
    }
    args
}

/// The row these words are, with the words as carried out; `None` when they are no row.
pub fn resolve(args: &[String]) -> Option<Parsed> {
    // The short way to switch a screen's captions is its own row, weighed as the `screen set` it
    // is carried out as.
    if crate::screen_cli::short_form(args).is_some() {
        return by_id("screen.voxlive").map(|spec| Parsed {
            spec,
            words: carried_out(args),
            typed: args.to_vec(),
            dry_for: None,
        });
    }
    let words = carried_out(args);
    row_of(&words).map(|spec| Parsed { spec, words, typed: args.to_vec(), dry_for: None })
}

/// The row of this id.
pub fn by_id(id: &str) -> Option<&'static Spec> {
    CATALOG.iter().find(|spec| spec.id == id)
}

/// Whether a typed first word, lowercased, begins a row whose first word is `word`: the same
/// word, or one a handler takes in its place (`prev`, `back`).
pub fn begins(typed: &str, word: &str) -> bool {
    same(typed, 0, typed, word)
}

/// Whether a typed word is a row's word at this place.
fn same(first: &str, at: usize, typed: &str, word: &str) -> bool {
    typed == word
        || ALIASES.iter().any(|(after, alias, meant)| {
            (if at == 0 { after.is_empty() } else { *after == first }) && *alias == typed && *meant == word
        })
}

fn row_of(words: &[String]) -> Option<&'static Spec> {
    let lower: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let first = lower.first()?;
    if let Some((_, id)) = SHORT_FORMS.iter().find(|(form, _)| lower.iter().eq(form.iter())) {
        return by_id(id);
    }
    // `slide SONG N` reads a slide, whatever the song is called (Timer, Macro, Text), as its
    // handler reads it first: every change takes more words.
    if first == "slide" && crate::slide_cli::reads_a_slide(words) {
        return by_id("slide");
    }
    // The rows these words begin with, the most words first.
    let mut most = 0;
    let mut group: Vec<&'static Spec> = Vec::new();
    for spec in CATALOG {
        let len = spec.words.len();
        if len > lower.len() || len < most {
            continue;
        }
        if !spec.words.iter().zip(&lower).enumerate().all(|(at, (word, typed))| same(first, at, typed, word)) {
            continue;
        }
        if len > most {
            most = len;
            group.clear();
        }
        group.push(spec);
    }
    let rest = &lower[most..];
    let typed = &words[most..];
    let spec = match group.as_slice() {
        [] => return None,
        [one] => *one,
        _ => tell_apart(&group, rest, typed)?,
    };
    // `slide SONG N` is weighed above, as its handler reads it first; any other `slide WORD …` is
    // a change, of a row of its own, or no row: never a read whatever its verb.
    if spec.id == "slide" {
        return None;
    }
    fits(spec, rest).then_some(spec)
}

/// Whether the words after a row's own fit it. A row that takes nothing takes none, or those of
/// one of its examples (`canva status`, `deck list`); `status` reads no words after it but a wait
/// (its own row). A row whose first word after its own is a choice takes one of its choices
/// there, so a word its handler might read as something else (a sub-command added later) is no
/// row. Any other words fit a row that takes something: its handler says what doesn't.
fn fits(spec: &Spec, rest: &[String]) -> bool {
    // The short way to switch a screen's captions is reached only through `resolve`.
    if spec.id == "screen.voxlive" {
        return false;
    }
    if spec.params.is_empty() && !rest.is_empty() && spec.id != "status" {
        return spec.examples.iter().any(|example| {
            let words: Vec<String> = example.split_whitespace().skip(spec.words.len()).map(str::to_lowercase).collect();
            words == rest
        });
    }
    // A row that takes only switches (`playlists --rev`) takes no other word, but those of its
    // examples (`song reload all`), in any order: `playlists zzz` and `playlists --json` are no
    // row.
    let switch = |param: &Param| match *param {
        Param::Flag { word } | Param::Optional(&Param::Flag { word }) => Some(word),
        _ => None,
    };
    if !spec.params.is_empty() && spec.params.iter().all(|param| switch(param).is_some()) {
        return rest.iter().all(|typed| {
            spec.params.iter().any(|param| switch(param) == Some(typed.as_str()))
                || spec.examples.iter().any(|example| {
                    example.split_whitespace().skip(spec.words.len()).any(|word| word.eq_ignore_ascii_case(typed))
                })
        });
    }
    let choices = match spec.params.first() {
        Some(&Param::Choice { key, values } | &Param::Optional(&Param::Choice { key, values }))
            if !key.starts_with('-') =>
        {
            Some(values)
        }
        _ => None,
    };
    match (choices, rest.first()) {
        (Some(values), Some(word)) => values.contains(&word.as_str()),
        _ => true,
    }
}

/// Where, among the words after `bible`, the option is that makes it more than looking a passage up
/// or showing it. Of the options `--show` alone, and `--expect MARK` with it (it can only refuse),
/// leave the passage out of every playlist. The word after `--expect` is weighed as any other, so no
/// option hides there.
pub(super) fn bible_keeps(rest: &[String]) -> Option<usize> {
    let shows = rest.iter().any(|w| w == "--show");
    rest.iter().position(|w| w.starts_with("--") && w != "--show" && !(shows && w == "--expect"))
}

/// Which of the rows that share their words these are, read as the handler reads them; `None`
/// for a shape none of them is. `rest` is the words after the shared ones in lower case, `typed`
/// the same as typed.
fn tell_apart(group: &[&'static Spec], rest: &[String], typed: &[String]) -> Option<&'static Spec> {
    let pick = |id: &str| group.iter().copied().find(|spec| spec.id == id);
    let has = |word: &str| rest.iter().any(|w| w == word);
    let either = |yes: bool, one: &str, other: &str| pick(if yes { one } else { other });
    let on_off = |at: usize| rest.get(at).is_some_and(|w| w == "on" || w == "off");
    let alone_or = |words: &[&str]| rest.is_empty() || (rest.len() == 1 && words.contains(&rest[0].as_str()));
    match group[0].words.join(" ").as_str() {
        "status" => either(has("--wait"), "status.wait", "status"),
        "slides" => either(has("--full"), "slides.full", "slides"),
        "menu" => either(rest.is_empty(), "menu", "menu.choose"),
        // `--aim ITEM [--rev REV]`, `--going-on`, both or nothing.
        "next" if has("--aim") => pick("next.aim"),
        "previous" if has("--aim") => pick("previous.aim"),
        "next" | "previous" => (rest.is_empty() || (rest.len() == 1 && has("--going-on"))).then(|| group[0]),
        "go" => either(has("--aim"), "go.aim", "go"),
        "pick" => match rest {
            [] => pick("pick"),
            [n] if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => pick("pick.slide"),
            [step] if matches!(step.as_str(), "next" | "previous" | "prev") => pick("pick.step"),
            _ => None,
        },
        "video level" => either(rest.is_empty(), "video.level", "video.level-set"),
        "media move" => either(has("to"), "media.move-to", "media.move"),
        // Any option after `show` is the quick message's words (`--text`).
        "message show" => either(rest.iter().any(|w| w.starts_with("--")), "message.show-text", "message.show"),
        // A source by its name alone, else an address or a file (`--json {…}` among them).
        "source test" => either(rest.len() == 1, "source.test", "source.test-address"),
        // More words than the name could end in a picture.
        "prop new" => either(rest.len() > 1, "prop.new-picture", "prop.new"),
        "media-playlist follow" => {
            either(rest.len() == 2 && rest[1] == "off", "media-playlist.follow-off", "media-playlist.follow")
        }
        "voxlive look" => either(rest.iter().any(|w| w.contains('=')), "voxlive.look-set", "voxlive.look"),
        "audio pause" => either(rest.is_empty(), "audio.pause", "audio.pause-set"),
        "mixer ceiling" => either(rest.is_empty(), "mixer.ceiling", "mixer.ceiling-set"),
        "mixer link" => either(rest.is_empty(), "mixer.link", "mixer.link-set"),
        "mixer follow" => match rest {
            [] => pick("mixer.follow"),
            [_, off] if off == "off" => pick("mixer.follow-off"),
            _ => pick("mixer.follow-set"),
        },
        "atem" => match rest {
            _ if alone_or(&["status"]) => pick("atem"),
            [_] if on_off(0) => pick("atem.switch"),
            _ => None,
        },
        // Alone it reads each input's sound; an input and what to set it to set it.
        "atem audio" => either(rest.is_empty(), "atem.audio", "atem.audio-set"),
        "atem dsk" => pick(if has("tie") {
            "atem.dsk-tie"
        } else if has("premultiplied") {
            "atem.dsk-premultiplied"
        } else if has("fill") || has("key") {
            "atem.dsk-sources"
        } else {
            "atem.dsk"
        }),
        "deck" => match rest {
            _ if alone_or(&["list"]) => pick("deck"),
            _ if on_off(0) && rest.len() <= 2 => pick("deck.switch"),
            _ => None,
        },
        // A key's picture is a file on the computer, wherever in the words it is named.
        "deck set" => either(rest.iter().any(|w| w.starts_with("--picture")), "deck.set-picture", "deck.set"),
        "deck clear" => either(rest.is_empty(), "deck.clear-all", "deck.clear"),
        "bible" => either(bible_keeps(rest).is_some(), "bible.add", "bible"),
        "bible rows" => either(rest.is_empty(), "bible.rows", "bible.rows-set"),
        "bible options" => either(rest.is_empty(), "bible.options", "bible.options-set"),
        "bible view" => either(rest.is_empty(), "bible.view", "bible.view-set"),
        "bible books" => either(rest.is_empty(), "bible.books", "bible.books-set"),
        "bible language" => either(rest.is_empty(), "bible.language", "bible.language-set"),
        // A Bible SoftPresenter offers, by its name alone; anything else is a file.
        "bible install" => either(
            typed.len() == 1 && crate::bible::offered_named(&typed[0]).is_some(),
            "bible.install",
            "bible.install-file",
        ),
        // `song new`'s options are read as the command reads them, and a title of more than one
        // word could end in a file.
        "song new" => pick(if !crate::one_step_cli::song_new_title_is_one_word(typed) {
            "song.new-file"
        } else if has("--theme") || has("--template") || has("--playlist") {
            "song.new-into"
        } else if has("--words") {
            "song.new-words"
        } else if has("--blank") {
            "song.new-blank"
        } else {
            "song.new"
        }),
        "song import" => pick(if has("--playlist") || has("--name") || has("--theme") {
            "song.import-into"
        } else if rest.first().is_some_and(|file| file.ends_with(".sppack")) {
            "song.import-pack"
        } else if rest.first().is_some_and(|file| crate::deck::reads_as_slides(std::path::Path::new(file.as_str()))) {
            "song.import-pptx"
        } else {
            "song.import"
        }),
        "songs find" => pick(if has("--import") {
            "songs.find-import"
        } else if has("--report") {
            "songs.find-report"
        } else if has("--undo") {
            "songs.find-undo"
        } else {
            "songs.find"
        }),
        "playlist move" => either(has("to"), "playlist.move", "playlist.move-in-list"),
        "library tidy" => either(has("--apply"), "library.tidy-apply", "library.tidy"),
        // The song alone reads its details; any word more sets them.
        "song info" => either(rest.len() > 1, "song.info-set", "song.info"),
        "song arrangement" => match rest.get(1).map(String::as_str) {
            Some("use") => pick("song.arrangement.use"),
            Some("set") => pick("song.arrangement.set"),
            Some("delete") => pick("song.arrangement.delete"),
            Some("chorus-after") => pick("song.arrangement.chorus-after"),
            _ => None,
        },
        // A song given as more than one word could end in a file.
        "song text" => either(rest.len() > 1, "song.text-file", "song.text"),
        // What is left of the words, less `--now`, is the song's name: nothing, or "all", is every
        // song.
        "song reload" => {
            let named = typed.iter().filter(|w| *w != "--now").cloned().collect::<Vec<_>>().join(" ");
            either(
                named.trim().is_empty() || named.trim().eq_ignore_ascii_case("all"),
                "song.reload-all",
                "song.reload",
            )
        }
        "slide add" => pick(if has("--blank") {
            "slide.add-blank"
        } else if has("--media") {
            "slide.add-media"
        } else {
            "slide.add"
        }),
        // Taking a web page off a slide, or putting one on.
        "slide web" => either(
            typed.last().is_some_and(|w| w.eq_ignore_ascii_case("off") || w.eq_ignore_ascii_case("none")),
            "slide.web-off",
            "slide.web",
        ),
        // Where a screen added goes follows its first `on` (`on ndi NAME`).
        "screen add" => {
            let on_ndi =
                rest.iter().position(|w| w == "on").is_some_and(|at| rest.get(at + 1).is_some_and(|w| w == "ndi"));
            either(on_ndi || sends_over_ndi(rest), "screen.add-ndi", "screen.add")
        }
        "screen set" => either(sends_over_ndi(rest), "screen.set-ndi", "screen.set"),
        // The strictest row a key typed takes: the computer's sign-in items, then the language.
        "settings set" if rest.iter().any(|w| w.starts_with("start_at_login=")) => pick("settings.set-start-at-login"),
        "settings set" => {
            either(rest.iter().any(|w| w.starts_with("language=")), "settings.set-language", "settings.set")
        }
        // A question's answer, after the notice's number: the kind of question is its prefix.
        "notices answer" => {
            let answered = |prefix: &str| rest.iter().skip(1).any(|w| w.starts_with(prefix));
            pick(if answered("mirror:") {
                "notices.answer-mirror"
            } else if answered("keychain:") {
                "notices.answer-keychain"
            } else if answered(crate::camera_access::ANSWERS) {
                "notices.answer-camera"
            } else if answered("reports:") {
                "notices.answer-reports"
            } else if answered("agent:") {
                "notices.answer-agent"
            } else if answered("copies:") {
                "notices.answer-copies"
            } else {
                "notices.answer"
            })
        }
        "reports" => either(on_off(0) && rest.len() == 1, "reports.switch", "reports"),
        "remote" => either(on_off(0) && rest.len() == 1, "remote.switch", "remote"),
        "mirror" => either(on_off(0) && rest.len() == 1, "mirror.switch", "mirror"),
        "remote overlays" => either(on_off(0) && rest.len() == 1, "remote.overlays-switch", "remote.overlays"),
        // A web page box, read as the command reads it: put up at the computer only. A picture of
        // the media bin is a row of its own.
        "object add" | "object set" => {
            let whole: Vec<String> =
                group[0].words.iter().map(|word| (*word).to_owned()).chain(typed.iter().cloned()).collect();
            let web = crate::commands::objects::asks_for_a_web_page(&whole);
            pick(match (group[0].words[1], web) {
                ("add", true) => "object.add-web",
                ("add", false) if crate::commands::objects::adds_media(&whole) => "object.add-media",
                ("add", false) => "object.add",
                (_, true) => "object.set-url",
                _ => "object.set",
            })
        }
        // A prop's settings start at the first `key=value`, after its name; `picture=` among them
        // gives it a picture of the media bin.
        "prop set" => {
            let settings = typed.iter().position(|w| crate::commands::objects::is_setting(w)).filter(|at| *at > 0);
            let picture = settings.is_some_and(|at| {
                typed[at..]
                    .iter()
                    .any(|w| w.split_once('=').is_some_and(|(key, _)| key.eq_ignore_ascii_case("picture")))
            });
            either(picture, "prop.set-picture", "prop.set")
        }
        // `to VERSION` copies the template into one of the theme's versions.
        "theme template duplicate" => either(
            crate::theme_cli::duplicates_to_a_version(typed),
            "theme.template-copy-to",
            "theme.template-duplicate",
        ),
        "remote pair" => pick(if has("--read") {
            "remote.pair-read"
        } else if has("--main") {
            "remote.pair-main"
        } else {
            "remote.pair"
        }),
        _ => None,
    }
}

/// Whether a screen's settings send it over NDI: an output set to it, anywhere in its words (a
/// screen called NDI is just its name).
fn sends_over_ndi(rest: &[String]) -> bool {
    rest.iter().any(|word| word.starts_with("output=ndi"))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// An example's words as the app receives them (as the catalog's tests split them).
    pub(crate) fn received(spec: &Spec, example: &str) -> Vec<String> {
        let mut words = Vec::new();
        let mut word = String::new();
        let (mut quoted, mut single, mut started) = (false, false, false);
        for c in example.chars() {
            match c {
                '\'' if !quoted => {
                    single = !single;
                    started = true;
                }
                c if single => word.push(c),
                '"' => {
                    quoted = !quoted;
                    started = true;
                }
                ' ' if !quoted => {
                    if started {
                        words.push(std::mem::take(&mut word));
                    }
                    started = false;
                }
                c => {
                    word.push(c);
                    started = true;
                }
            }
        }
        if started {
            words.push(word);
        }
        if spec.params.iter().any(|param| matches!(param, Param::Secret { .. })) {
            words.push("secret-kept-out-7f3a".to_owned());
        }
        words
    }

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    fn id_of(line: &str) -> Option<&'static str> {
        resolve(&words(line)).map(|parsed| parsed.spec.id)
    }

    /// Every example of every row is that row, so every list made from the table says of it what
    /// its row says.
    #[test]
    fn every_example_is_its_own_row() {
        let mut wrong = BTreeMap::new();
        for spec in CATALOG {
            for example in spec.examples {
                let found = resolve(&received(spec, example)).map(|parsed| parsed.spec.id);
                if found != Some(spec.id) {
                    wrong.insert(*example, (spec.id, found));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Rows that share their words are told apart, every group of them.
    #[test]
    fn every_group_of_rows_sharing_words_is_told_apart() {
        let mut groups: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for spec in CATALOG {
            groups.entry(spec.words.join(" ")).or_default().push(spec.id);
        }
        for (words, ids) in groups.iter().filter(|(_, ids)| ids.len() > 1) {
            let group: Vec<_> = ids.iter().filter_map(|id| by_id(id)).collect();
            for spec in &group {
                for example in spec.examples {
                    let args = received(spec, example);
                    let rest: Vec<String> = args[spec.words.len()..].iter().map(|w| w.to_lowercase()).collect();
                    let typed = &args[spec.words.len()..];
                    assert_eq!(
                        tell_apart(&group, &rest, typed).map(|found| found.id),
                        Some(spec.id),
                        "{words}: “{example}”"
                    );
                }
            }
        }
    }

    /// Words no row has, or a shape the rows of its words don't take, are no row.
    #[test]
    fn what_no_row_is_is_none() {
        for line in [
            "",
            "frobnicate now",
            "song frob x",
            "media import x",
            "settings reset",
            "notices forget 3",
            "catalog frobnicate",
            "songbook frobnicate",
            "install-cli",
            "next --foo",
            "next --going-on now",
            "first --going-on",
            "pick 3 4",
            "pick sideways",
            "media foo",
            "songs X",
            "atem frob",
            "deck on A1 B2",
            "song arrangement Amazing",
            "screen Front output=ndi:Church voxlive on",
            "screen output=ndi:Church voxlive on",
            "outputs list",
            "songbook",
            "sources add feed file /etc/passwd",
            "output add file /etc",
            "output add",
            "update agree maybe",
            "update daily yes",
        ] {
            assert_eq!(id_of(line), None, "{line}");
        }
    }

    /// Shapes the handlers take that the old lists weighed one by one.
    #[test]
    fn the_shapes_the_handlers_take_are_their_rows() {
        for (line, id) in [
            ("STATUS", "status"),
            ("status --wait 5", "status.wait"),
            ("playlists --rev", "playlists"),
            ("prev", "previous"),
            ("back --aim 2", "previous.aim"),
            ("next --going-on", "next"),
            ("back --going-on", "previous"),
            ("next --aim 2 --going-on", "next.aim"),
            ("next --going-on --aim 2", "next.aim"),
            ("audio back", "audio.previous"),
            ("media prev", "media.previous"),
            ("pick prev", "pick.step"),
            ("source delete feed", "source.remove"),
            ("output delete osc-3", "output.remove"),
            ("source", "source.list"),
            ("output", "output.list"),
            ("version", "version.list"),
            ("catalog status", "catalog"),
            ("canva status", "canva"),
            // The handlers' `None | Some("status")` and `Some("list")`: the bare row's examples.
            ("mixer status", "mixer"),
            ("atem status", "atem"),
            ("update status", "update"),
            ("update agree yes", "update.agree"),
            ("Update Agree NO", "update.agree"),
            ("remote status", "remote"),
            ("mirror status", "mirror"),
            ("room list", "room"),
            ("deck list", "deck"),
            ("catalog languages", "catalog"),
            ("song --library Hymns import /etc/hosts", "song.import"),
            ("song --library Hymns new Title", "song.new"),
            ("song new Two words", "song.new-file"),
            ("song new Title --theme Hymns /etc/hosts", "song.new-file"),
            ("song new Title --blank --template Words --playlist Sunday", "song.new-into"),
            ("screen Stream voxlive off", "screen.voxlive"),
            ("screen set Front OUTPUT=NDI:Church", "screen.set-ndi"),
            ("screen add audience Stream on ndi Church", "screen.add-ndi"),
            ("screen set NDI name=Band", "screen.set"),
            ("screen add audience NDI on window", "screen.add"),
            ("song reload --now ALL", "song.reload-all"),
            ("song reload all the", "song.reload"),
            ("bible install ASV --name x", "bible.install-file"),
            ("bible John 3:16 --show", "bible"),
            ("bible John 3:16 --show --expect PSA.22.1-22.6/syn:synodal/verse", "bible"),
            ("bible John 3:16 --expect PSA.22.1-22.6/syn:synodal/verse", "bible.add"),
            ("bible John 3:16 --show --expect --add", "bible.add"),
            ("bible John 3:16 --show --expect PSA.22.1-22.6/syn:synodal/verse --add", "bible.add"),
            ("bible John 3:16 --foo", "bible.add"),
            ("media-playlist follow Loop /Users", "media-playlist.follow"),
            ("slide web Amazing 2 NONE", "slide.web-off"),
            ("notices answer 3 MIRROR:deny", "notices.answer-mirror"),
            ("notices answer 3 Reports:off", "notices.answer-reports"),
            ("notices answer 3 AGENT:allow", "notices.answer-agent"),
            ("notices answer 3 CAMERA:settings", "notices.answer-camera"),
            ("notices answer 3 copies:leave", "notices.answer-copies"),
            ("notices answer 3 Copies:Copy", "notices.answer-copies"),
            ("settings set continuous=on LANGUAGE=en", "settings.set-language"),
            ("settings set language=en START_AT_LOGIN=on", "settings.set-start-at-login"),
            ("settings set live_edit=on", "settings.set"),
            ("deck set 1 9 Logo --picture=logo.png", "deck.set-picture"),
            ("LIBRARY Tidy --apply --keep-numbers", "library.tidy-apply"),
            ("song info Amazing Grace", "song.info-set"),
            ("audio pause on", "audio.pause-set"),
            ("source add feed file /etc/passwd", "source.add"),
            ("source test feed file totals.json", "source.test-address"),
            ("slide Timer 1", "slide"),
            ("slide macro 2 --json", "slide"),
            ("slide timer Timer 1 Sermon", "slide.timer"),
            ("source add --json {}", "source.add"),
            // As the handler reads it: `version usual` is `version off`.
            ("version usual", "version.off"),
            ("view reflow", "view.words"),
        ] {
            assert_eq!(id_of(line), Some(id), "{line}");
        }
        // A word a row doesn't take is still no row: a switch's words are on and off, and a
        // command that takes none takes no other word, `--json` among them (the reply's data is
        // there either way).
        // `slide` reads a slide only as `slide SONG N`.
        for line in [
            "audience yes",
            "audience maybe",
            "playlists zzz",
            "playlists --json",
            "screens --json",
            "next foo",
            "slide zzz text Hymn 2 x",
            "slide Hymn",
            "slide Amazing Grace 2",
        ] {
            assert_eq!(id_of(line), None, "{line}");
        }
    }

    /// A command is decided by the row with the most of its words: a row's words and more that
    /// are a longer row's are that longer row's, never the shorter one's (`stage message clear`
    /// is never `stage message`'s, nor `playlist add …` the `playlist` that reads one).
    #[test]
    fn the_row_with_the_most_of_the_words_decides() {
        let mut weighed = 0;
        for short in CATALOG {
            let longer = CATALOG.iter().filter(|long| long.words.len() > short.words.len());
            for long in longer.filter(|long| long.words.starts_with(short.words)) {
                for example in long.examples {
                    let found = resolve(&received(long, example)).unwrap_or_else(|| panic!("{example} is no row"));
                    assert_eq!(
                        found.spec.words, long.words,
                        "{example}: {} decided it, not {}",
                        found.spec.id, long.id
                    );
                    weighed += 1;
                }
            }
        }
        assert!(weighed > 250, "{weighed}");
        // And with a shorter row's words before more that are no row's, as a change the handler
        // doesn't take: no row, not the shorter one, for a shorter row that takes no such word.
        for line in ["stage message clear now", "stage zzz", "stage layouts zzz", "playlists zzz", "slide zzz Hymn 2"] {
            assert_eq!(id_of(line), None, "{line}");
        }
    }
}
