//! A dry run: what a command would do, said without carrying it out (`dry_run: true` on the
//! control socket, the Remote Control WebSocket and `run_command`). The reply says which of two
//! kinds it is (`data.dry_run`). Either way the command is read as its row
//! (`commands::resolve`) and put to the same decision as when it is sent, for whoever sends it
//! (by the caller, before [`App::dry_run`]; a refusal there is marked `policy`), and nothing is
//! carried out, kept by a key, asked about or shown in the window.
//!
//! - `plan`, for a row carried out by plan and apply (`commands::perform`):
//!   its plan is made, as when it is sent, and said: what it would change, in words
//!   (`data.plan`) and in `data.changed` as the real call's reply names it, or the very refusal
//!   the command would get, with its code. Only the real call knows a new item's id, the id a
//!   new slide or copy gets (and so the revision of its song, which the plan leaves out), reads
//!   a song again whose file changed outside the app, or puts a song's new title into the
//!   playlists before it starts; `data.changed` can differ by those.
//! - `policy`, for every other row: what needs no change is looked at, the things it names, if
//!   it depends on them as they were read (`if_rev`), and that the things it names are there.
//!   Whether the change itself would go through isn't known until it is made.

use serde_json::{Value, json};

use super::revs::Reader;
use super::{Reply, find_by_id, forget_noted, playlist_order_words, refusal_of};
use crate::commands::catalog::{CATALOG, Kind, Param, Reach, Spec};
use crate::commands::codes::Code;
use crate::commands::perform::{Refusal, planned};
use crate::commands::render;
use crate::commands::resolve::Parsed;
use crate::commands::resolve::resolve;
use crate::commands::structured::{key_of, params_of};
use crate::i18n::tf;

/// What a dry run's reply says in `data.dry_run`, refused or not: the policy kind.
pub const KIND: &str = "policy";

/// The same for a row carried out by plan and apply, once the decision has let it by: the plan
/// kind.
pub const PLAN: &str = "plan";

impl crate::App {
    /// A dry run of `args`, which the caller has put to the decision for whoever sent them and
    /// found allowed (`asks_first`: allowed only with the person's yes, which a dry run never
    /// asks for). Its reply: the row, what it changes and whether undo takes it back, and what was
    /// looked at; or the refusal the command would get from what was looked at, with the same
    /// code (`changed`, `not_found`, `ambiguous`, `usage`, `unknown_command`). `reader` is who
    /// sent it, for what an `if_rev` refusal may name (`revs::Reader`).
    ///
    /// A row carried out by plan and apply answers from its plan: what it would change, or the
    /// refusal the command would get.
    pub(crate) fn dry_run(&self, args: &[String], if_rev: Option<&Value>, asks_first: bool, reader: Reader) -> Reply {
        match planned(args) {
            Some(mut parsed) => {
                parsed.dry_for = Some(reader);
                marked(self.dry_run_planned(&parsed, if_rev, asks_first, reader), PLAN)
            }
            None => self.dry_run_unplanned(args, if_rev, asks_first, reader),
        }
    }

    /// A dry run of the policy kind, whatever the row: for a command its sender's own rules carry
    /// out in place of its row's plan (an assistant's `screen set`, `App::mcp_screen_setup`).
    pub(crate) fn dry_run_unplanned(
        &self,
        args: &[String],
        if_rev: Option<&Value>,
        asks_first: bool,
        reader: Reader,
    ) -> Reply {
        marked(self.dry_run_of(args, if_rev, asks_first, reader), KIND)
    }

    /// A dry run of a row carried out by plan and apply: what `control()` checks first (`if_rev`,
    /// the playlists' order sent with it), then its plan, made as when it is sent.
    fn dry_run_planned(&self, parsed: &Parsed, if_rev: Option<&Value>, asks_first: bool, reader: Reader) -> Reply {
        let spec = parsed.spec;
        if let Some(refused) = computers_alone(parsed, reader) {
            return refused;
        }
        if let Some(refused) = self.refused_by_if_rev(if_rev, reader) {
            return refused;
        }
        let mut checked: Vec<&str> = vec!["policy"];
        if if_rev.is_some() {
            checked.push("if_rev");
        }
        let (_, order_rev) = playlist_order_words(&parsed.typed);
        if let Some(refused) = self.refused_by_order(order_rev) {
            return refused;
        }
        if order_rev.is_some() {
            checked.push("order");
        }
        forget_noted();
        let Some(run) = spec.run else { return Reply::failed(format!("{} has no plan.", spec.id)) };
        let plan = match (run.plan)(self, parsed) {
            Ok(plan) => plan,
            Err(Refusal(refused)) => return refused,
        };
        checked.push("plan");
        let words = plan.words();
        let text = if asks_first {
            tf(
                "control.dry_run.plan_asks_first",
                "{plan} SoftPresenter asks first when it is sent. Nothing was done.",
                &[("plan", &words)],
            )
        } else {
            tf("control.dry_run.plan", "{plan} Nothing was done: this was a dry run.", &[("plan", &words)])
        };
        // What it would make, change or take out in `data.changed`, as the real call's reply
        // names them (left out when nothing, as there); the plan's words, what it acts on and
        // the details of the change in `data.plan`.
        let mut data = row_data(spec, &parsed.words, &checked, asks_first);
        let changed = plan.changed(self);
        if !changed.is_empty() || plan.always_names_changes() {
            data["changed"] = json!(changed);
        }
        let mut said = plan.data();
        said["words"] = json!(words);
        data["plan"] = said;
        Reply::with(text, data)
    }

    fn dry_run_of(&self, args: &[String], if_rev: Option<&Value>, asks_first: bool, reader: Reader) -> Reply {
        let Some(parsed) = resolve(args) else { return no_row(args) };
        let spec = parsed.spec;
        if let Some(refused) = self.refused_by_if_rev(if_rev, reader) {
            return refused;
        }
        // Whether a page may take the next step back is known before it is taken.
        if matches!(spec.id, "undo" | "redo")
            && let Some(refused) = self.undo_refused_to_a_page(spec.id == "redo")
        {
            return refused;
        }
        let mut checked: Vec<&str> = vec!["policy"];
        if if_rev.is_some() {
            checked.push("if_rev");
        }
        if let Some(params) = &params(spec, args) {
            for param in spec.params {
                let Some((key, kind)) = looked_for(spec, param) else { continue };
                let Some(typed) = params.get(key).and_then(Value::as_str) else { continue };
                if let Err(why) = self.find_named(kind, typed) {
                    return refusal_of(why, spec.words[0]);
                }
                checked.push(key);
            }
        }
        let text = if asks_first {
            tf(
                "control.dry_run.asks_first",
                "Allowed with a yes: {cmd}. SoftPresenter asks first when it is sent. Nothing was done.",
                &[("cmd", spec.id)],
            )
        } else {
            tf(
                "control.dry_run.allowed",
                "Allowed: {cmd}. Nothing was done: a dry run checks whether it may be sent and what it names, not the change itself.",
                &[("cmd", spec.id)],
            )
        };
        Reply::with(text, row_data(spec, args, &checked, asks_first))
    }

    /// Whether the thing of `kind` named `typed` is there, found as the command's handler finds
    /// it (by name, number or id); its refusal, noted with its code, if not.
    fn find_named(&self, kind: Kind, typed: &str) -> Result<(), String> {
        let look = |what: &str, things: Vec<(String, sp_model::Uuid)>| {
            let (names, ids): (Vec<String>, Vec<sp_model::Uuid>) = things.into_iter().unzip();
            find_by_id(what, &names, &ids, typed).map(drop)
        };
        let state = self.running.as_ref().map(|running| &running.home_state);
        match (kind, state) {
            (Kind::Song, _) => self.find_song_as_is(typed).map(drop),
            (Kind::Playlist, Some(_)) => self.playlist_at_for_cli(Some(typed)).map(drop),
            (Kind::Theme, _) => look("theme", self.themes.iter().map(|theme| (theme.name.clone(), theme.id)).collect()),
            (Kind::Screen, Some(state)) => {
                look("screen", state.screens.iter().map(|screen| (screen.name.clone(), screen.id)).collect())
            }
            (Kind::Message, Some(state)) => {
                look("message", state.messages.iter().map(|m| (m.name.clone(), m.id)).collect())
            }
            (Kind::Prop, Some(state)) => look("prop", state.props.iter().map(|p| (p.name.clone(), p.id)).collect()),
            (Kind::Timer, Some(state)) => look("timer", state.timers.iter().map(|t| (t.name.clone(), t.id)).collect()),
            (Kind::Macro, Some(state)) => look("macro", state.macros.iter().map(|m| (m.name.clone(), m.id)).collect()),
            // Not ready yet, or a kind a dry run doesn't look for: the handler says.
            _ => Ok(()),
        }
    }
}

/// What a dry run says of the row either way: its id, what it does and changes, whether undo
/// takes it back, who it is open to, the params as the structured form gives them (a secret's
/// never said back), what was looked at, and whether it asks first.
fn row_data(spec: &Spec, args: &[String], checked: &[&str], asks_first: bool) -> Value {
    let row = render::row(spec);
    json!({
        "id": spec.id,
        "access": row["access"],
        "undo": row["undo"],
        "touches": row["touches"],
        "finishes": row["finishes"],
        "reach": row["reach"],
        "params": params(spec, args),
        "checked": checked,
        "asks_first": asks_first,
    })
}

/// The params as the structured form gives them, when the words read as the row's; a secret's
/// never said back, nor what the log leaves out of a source's, an output's or a room's words
/// (`Spec::logs`): an address or a header can hold a key, and a room's code lets a computer in.
fn params(spec: &Spec, args: &[String]) -> Option<serde_json::Map<String, Value>> {
    params_of(spec, args).ok().map(|mut params| {
        if let (Some(kept), "source" | "output" | "room") = (spec.logs, spec.words[0]) {
            let said: Vec<&str> = spec.params.iter().take(kept).map(key_of).collect();
            params.retain(|key, _| said.contains(&key.as_str()));
        }
        for param in spec.params {
            if let &Param::Secret { key } = bare(param) {
                params.remove(key);
            }
        }
        params
    })
}

/// The reply marked as a dry run's of this kind ([`KIND`], [`PLAN`]), refused or not.
pub(crate) fn marked(mut reply: Reply, kind: &str) -> Reply {
    if !reply.data.is_object() {
        reply.data = json!({});
    }
    if let Some(fields) = reply.data.as_object_mut() {
        fields.insert("dry_run".to_owned(), json!(kind));
    }
    reply
}

/// A dry run's refusal for something before the command is read (its shape, the decision), as
/// the command itself would be refused, marked as a dry run's of the policy kind: nothing was
/// planned.
pub(crate) fn refused(code: Code, text: impl Into<String>) -> Reply {
    marked(Reply::refused(code, text.into()), KIND)
}

/// A row that is the computer's alone, planned for a page or an assistant: refused as the
/// decision refuses it, here too. The decision refuses it first; this holds even if it didn't,
/// for a plan may read at the computer (`song text SONG FILE` reads its file). (While its plan is
/// made, a dry run is marked as a page's or an assistant's as their real calls are, so the guards
/// behind the policy, `App::only_at_the_computer`, hold for it too.)
fn computers_alone(parsed: &Parsed, reader: Reader) -> Option<Reply> {
    use crate::commands::policy::{Principal, Refusal as Refused, Why, allowed};
    if parsed.spec.reach != Reach::Computer {
        return None;
    }
    Some(match reader {
        Reader::Computer => return None,
        Reader::Page { role, via } => {
            let refusal = allowed(Principal::Page { role, via }, parsed.spec, parsed)
                .err()
                .unwrap_or(Refused { code: Code::RefusedHere, why: Why::Command(parsed.spec.words.join(" ")) });
            refused(refusal.code, refusal.words())
        }
        Reader::Assistant { full: true, .. } => refused(Code::RefusedHere, crate::mcp::policy::AT_THE_COMPUTER),
        Reader::Assistant { full: false, .. } => {
            refused(Code::RefusedAssistant, "That is done at the computer, never by an AI assistant.")
        }
    })
}

/// A param without its `Optional` and `AfterKey`.
/// Whether a command the computer's own user sends would be refused for want of its yes: a row
/// that takes `--yes` (what can't be undone: a delete, a disconnect, a mixer scene), sent without
/// it. Its dry run says it is allowed with a yes.
pub(crate) fn wants_yes(args: &[String]) -> bool {
    let takes_yes = |spec: &Spec| spec.params.iter().any(|param| matches!(bare(param), Param::Flag { word: "--yes" }));
    resolve(args).is_some_and(|parsed| takes_yes(parsed.spec)) && !args.iter().any(|word| word == "--yes")
}

pub(crate) fn bare(param: &Param) -> &Param {
    match param {
        Param::Optional(inner) | Param::AfterKey(inner) => bare(inner),
        other => other,
    }
}

/// The name a dry run looks for, with its kind: a thing the command acts on, which must be there
/// for it to go through. Not a thing it makes (a row with `new`), nor where it puts something
/// (`to`, `--playlist`, which may be made then), nor the things of another row's world (a song
/// of the catalog's).
fn looked_for(spec: &Spec, param: &Param) -> Option<(&'static str, Kind)> {
    let &Param::Name { key, of } = bare(param) else { return None };
    if spec.words.contains(&"new") {
        return None;
    }
    let first = spec.words[0];
    let looked = match of {
        // `playlist add VoxLive …` names VoxLive's item, which isn't among the songs.
        Kind::Song => !matches!(first, "catalog" | "timelychurch") && spec.id != "playlist.add",
        Kind::Playlist => matches!(key, "playlist" | "in" | "from"),
        Kind::Theme => first == "theme",
        Kind::Screen => first == "screen",
        Kind::Message => first == "message",
        Kind::Prop => first == "prop",
        Kind::Timer => first == "timer",
        Kind::Macro => first == "macro",
        _ => false,
    };
    looked.then_some((key, of))
}

/// The words of no row: an unknown command, or a command's words in a shape it doesn't take.
fn no_row(args: &[String]) -> Reply {
    let first = args.first().map(|word| word.trim().to_lowercase()).unwrap_or_default();
    if !CATALOG.iter().any(|spec| spec.words.first() == Some(&first.as_str())) {
        return Reply::refused(Code::UnknownCommand, super::unknown_command(&first));
    }
    Reply::refused(
        Code::Usage,
        tf(
            "control.dry_run.no_row",
            "Those words aren't a shape of {command}: sp help {command} shows how it goes.",
            &[("command", &first)],
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::resolve::by_id;

    /// Every row that takes `--yes`, checked without it, wants its yes; with it, or a row that
    /// takes none, doesn't.
    #[test]
    fn a_command_that_takes_yes_wants_it() {
        let mut rows = 0;
        for spec in CATALOG {
            let takes_yes = spec.params.iter().any(|param| matches!(bare(param), Param::Flag { word: "--yes" }));
            for example in spec.examples {
                let typed = crate::commands::resolve::tests::received(spec, example);
                let without: Vec<String> = typed.iter().filter(|word| *word != "--yes").cloned().collect();
                if takes_yes {
                    assert!(wants_yes(&without), "{example}");
                    let mut with = without.clone();
                    with.push("--yes".to_owned());
                    assert!(!wants_yes(&with), "{example}");
                } else if resolve(&typed).is_some_and(|parsed| parsed.spec.id == spec.id) {
                    assert!(!wants_yes(&typed), "{example}");
                }
            }
            rows += usize::from(takes_yes);
        }
        assert!(rows >= 10, "{rows} rows take --yes");
    }

    /// A dry run looks for what a command acts on, never what it makes or where it puts it.
    #[test]
    fn a_dry_run_looks_for_what_a_command_acts_on() {
        let looked = |id: &str| -> Vec<&str> {
            let spec = by_id(id).unwrap();
            spec.params.iter().filter_map(|param| looked_for(spec, param)).map(|(key, _)| key).collect()
        };
        assert_eq!(looked("go"), ["song"]);
        assert_eq!(looked("playlist.go"), ["in"]);
        assert!(looked("playlist.add").is_empty(), "VoxLive's item, or a playlist that may be made");
        assert!(looked("song.new-into").is_empty(), "a new song names what it makes");
        assert!(looked("timer.new").is_empty());
        assert_eq!(looked("timer.start"), ["timer"]);
        assert!(looked("slide.timer").iter().all(|key| *key != "timer"), "a slide's timer may be off");
    }

    /// A row that is the computer's alone, its plan made in a dry run (`song text SONG FILE`
    /// reads its file): refused to every page and assistant before it is planned, whatever the
    /// decision before it said; the computer's own user is let by, and so is every page with
    /// a row open to it.
    #[test]
    fn a_dry_run_of_the_computers_own_row_is_refused_to_a_page_or_an_assistant() {
        use crate::remote::policy::{Role, Via};
        let typed = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect::<Vec<String>>();
        let file = planned(&typed(&["song", "text", "River", "/etc/hosts"])).expect("a planned row");
        assert_eq!((file.spec.id, file.spec.reach), ("song.text-file", Reach::Computer));
        assert!(computers_alone(&file, Reader::Computer).is_none());
        let mut readers = Vec::new();
        for role in [Role::Control, Role::Buttons, Role::Room, Role::Main, Role::Read] {
            for via in [Via::Password, Via::Paired, Via::Deck] {
                readers.push(Reader::Page { role, via });
            }
        }
        for full in [false, true] {
            for (allowed, screens) in [(false, false), (true, false), (true, true)] {
                readers.push(Reader::Assistant { switches: crate::mcp::Switches { allowed, screens }, full });
            }
        }
        for reader in readers {
            let refusal = computers_alone(&file, reader).unwrap_or_else(|| panic!("{reader:?} let by"));
            assert!(!refusal.ok, "{reader:?}");
            let code = refusal.code.as_deref().unwrap_or_default();
            assert!(code.starts_with("refused_"), "{reader:?}: {code}");
            assert_eq!(refusal.data["dry_run"], KIND, "{reader:?}");
        }
        let rename = planned(&typed(&["song", "rename", "River", "to", "Rivers"])).expect("a planned row");
        let page = Reader::Page { role: Role::Control, via: Via::Paired };
        assert!(computers_alone(&rename, page).is_none(), "a row open to pages");
    }

    /// A refusal before the command is read is marked as a dry run's too.
    #[test]
    fn a_dry_runs_refusal_says_so() {
        let reply = refused(Code::RefusedRole, "No.");
        assert_eq!((reply.code.as_deref(), reply.data["dry_run"].as_str()), (Some("refused_role"), Some(KIND)));
        assert_eq!(no_row(&["zzz".to_owned()]).code.as_deref(), Some("unknown_command"));
        assert_eq!(no_row(&["playlists".to_owned(), "zzz".to_owned()]).code.as_deref(), Some("usage"));
    }
}
