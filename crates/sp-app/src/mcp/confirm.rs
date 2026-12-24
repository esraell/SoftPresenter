//! The person's yes in SoftPresenter's own window, for an AI assistant's command that needs one
//! there: one that can't be undone (the window has a question for it: a deletion, a removal, a
//! disconnection, a song's version read again or written over its file) or that everyone watching
//! sees at once (the switcher's stream started or stopped, one of its own macros run, its recording
//! stopped), at whatever level lets it by; and while Live lock is on (`sp agents live-lock on`), each change to the screens Hold
//! holds (`App::changes_whats_up`: what puts up, moves on or takes off, a deletion, a screen's
//! setup, an edit to what is up).
//!
//! For an assistant `--yes` isn't consent: it types it as easily as any other word. So the app
//! answers such a command `needs_confirmation`, with `data.confirm: {token, question}`, and puts
//! the same question in its notices, with Allow and Don't Allow. The assistant sends the command
//! again with `confirm` (the token) once the person has answered there. The token:
//!
//! - is good for the session that asked, and exactly the words asked about and what they name
//!   (the question worded from them, each thing they name by its id and revision), and for one
//!   Live lock asks about, to what was up when it was asked and what would come of it (`outlook`):
//!   if any of that changed meanwhile (a song renamed, so the same words name another; one edited;
//!   the operator on another slide, so Next would put up another), the command is refused as
//!   `changed`, and has to be asked again;
//! - is good once, and for two minutes (one for Live lock's); Don't Allow, its time running out
//!   and Stop assistants each end it, and take its question out of the notices;
//! - is made only for a command every other check let by (the level, the never-list, Hold, the
//!   rate), so a question is never asked about something refused anyway. A dry run is told that
//!   it needs one, with the question, and no token is made and nothing is asked in the window.
//!
//! Where there is no window to ask in (a copy that runs its screens only), such a command is refused
//! with the reason: a question nobody sees is no question.
//!
//! The questions are answered in the window (the notice's keys), or at the computer with
//! `sp notices answer N agent:allow|agent:deny`; no page and no assistant can answer one (the
//! catalog keeps those answers at the computer, and the never-list refuses `notices answer` to
//! every agent). Kept in memory only, with the grants (`pane::View`).
//!
//! A question names things by their names, which an assistant under Full control may have just
//! chosen (a song renamed needs no yes): every name in it is cleaned and quoted
//! (`mcp::quoted_in_window`: one line, no format characters or quotation marks, and one too long
//! to show said to go on, with how much), so a name can't close its quote and say more, or show
//! other than it reads.

use std::time::{Duration, Instant};

use serde_json::json;

use super::grant::Who;
use super::outlook::Outlook;
use super::policy::Kind;
use crate::commands::codes::Code;
use crate::control::revs::{Kind as Rev, Reader};
use crate::control::{McpCall, Reply};
use crate::i18n::{t, tf};

/// How long a question about what can't be undone is good for.
pub const VALID_FOR: Duration = Duration::from_secs(120);
/// How long a question Live lock asks is good for.
pub const LIVE_VALID_FOR: Duration = Duration::from_secs(60);
/// The most questions one session may have open at once: a new one takes the oldest's place.
const MOST_PER_SESSION: usize = 3;
/// The most questions open at once, from every session.
const MOST: usize = 16;
/// The longest word of a command Live lock asks about: each is shown whole in the question.
pub(super) const SHOWN_MOST: usize = 300;

/// Why a command needs the person's yes in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The window has its own question for it: it can't be undone, or everyone watching the
    /// switcher's stream sees it at once.
    Irreversible,
    /// Live lock is on, and it changes what is up.
    LiveLock,
}

/// Where a question stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Waiting,
    Allowed,
    Denied,
}

struct Ask {
    /// Its own number, never used again in a run: what its notice is about (`Waiting::Agent`).
    number: u64,
    token: String,
    /// The session that asked (its id).
    session: String,
    /// The words asked about, without `--yes`.
    words: Vec<String>,
    /// What the yes is tied to: what the words name, by id and revision, and the question.
    seal: String,
    question: String,
    why: Why,
    at: Instant,
    lasts: Duration,
    answer: Answer,
}

/// The questions asked in the window for assistants' commands. Its `Debug` shows how many, never
/// a token.
#[derive(Default)]
pub struct Asks {
    list: Vec<Ask>,
    made: u64,
    /// The questions whose notices are to come out of the window's list: answered, ended, or
    /// out of time.
    ended: Vec<u64>,
}

impl std::fmt::Debug for Asks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Asks").field("open", &self.list.len()).field("made", &self.made).finish()
    }
}

/// What a command that needs a yes in the window meets.
#[derive(Debug, PartialEq, Eq)]
pub enum Met {
    /// No yes yet: a question with its token, `new` when it was asked just now (its number, for
    /// the window's notice), else the one asked before for the same words.
    Ask { token: String, question: String, new: Option<u64> },
    /// The person allowed it, and nothing it names has changed: carry it out.
    Allowed,
    /// The person said no.
    Denied,
    /// What the question named changed after it was asked.
    Changed,
    /// The token given is no open question of this session's about these words: made up, used,
    /// for other words, or out of time.
    Spent,
}

impl Asks {
    /// Forgets the questions whose time is up; their notices are to come out.
    fn forget_expired(&mut self, now: Instant) {
        let ended = &mut self.ended;
        self.list.retain(|ask| {
            let open = now.saturating_duration_since(ask.at) < ask.lasts;
            if !open {
                ended.push(ask.number);
            }
            open
        });
    }

    /// A command from `session` that needs the person's yes in the window (`why`), its `words`
    /// without `--yes`, tied to `seal`, asked as `question`; with `confirm`, the token a question
    /// gave. `Err` only when no token can be made (the system's random source didn't answer).
    #[allow(clippy::too_many_arguments)]
    pub fn meet(
        &mut self,
        session: &str,
        words: &[String],
        seal: &str,
        question: &str,
        why: Why,
        confirm: Option<&str>,
        now: Instant,
    ) -> Result<Met, String> {
        self.forget_expired(now);
        if let Some(token) = confirm {
            let found = self
                .list
                .iter()
                .position(|ask| ask.token == token && ask.session == session && ask.words == words && ask.why == why);
            let Some(at) = found else { return Ok(Met::Spent) };
            if self.list[at].answer == Answer::Waiting && self.list[at].seal == seal {
                let ask = &self.list[at];
                return Ok(Met::Ask { token: ask.token.clone(), question: ask.question.clone(), new: None });
            }
            let ask = self.list.remove(at);
            if ask.answer == Answer::Waiting {
                // Asked about what is no longer so: out of the window before anyone says yes to it.
                self.ended.push(ask.number);
                return Ok(Met::Changed);
            }
            return Ok(match ask.answer {
                Answer::Allowed if ask.seal == seal => Met::Allowed,
                Answer::Allowed => Met::Changed,
                Answer::Denied | Answer::Waiting => Met::Denied,
            });
        }
        // Asked already about these very words, and not answered yet: the same question.
        let asked = self.list.iter().find(|ask| {
            ask.session == session
                && ask.words == words
                && ask.why == why
                && ask.seal == seal
                && ask.answer == Answer::Waiting
        });
        if let Some(ask) = asked {
            return Ok(Met::Ask { token: ask.token.clone(), question: ask.question.clone(), new: None });
        }
        let token = crate::remote::auth::random_word(16)?;
        // One asked about these words as things were before gives way to this one.
        let ended = &mut self.ended;
        self.list.retain(|ask| {
            let stale = ask.session == session && ask.words == words && ask.why == why && ask.answer == Answer::Waiting;
            if stale {
                ended.push(ask.number);
            }
            !stale
        });
        // A few at a time for each session, and in all: the oldest gives way, its notice with it.
        let mine: Vec<usize> = (0..self.list.len()).filter(|at| self.list[*at].session == session).collect();
        if mine.len() >= MOST_PER_SESSION {
            let oldest = self.list.remove(mine[0]);
            self.ended.push(oldest.number);
        }
        if self.list.len() >= MOST {
            let oldest = self.list.remove(0);
            self.ended.push(oldest.number);
        }
        self.made += 1;
        let number = self.made;
        let lasts = lifetime(why);
        self.list.push(Ask {
            number,
            token: token.clone(),
            session: session.to_owned(),
            words: words.to_vec(),
            seal: seal.to_owned(),
            question: question.to_owned(),
            why,
            at: now,
            lasts,
            answer: Answer::Waiting,
        });
        Ok(Met::Ask { token, question: question.to_owned(), new: Some(number) })
    }

    /// The person's answer to question `number`, in the window: whether it was open and waiting.
    /// Its notice comes out either way.
    pub fn answer(&mut self, number: u64, yes: bool, now: Instant) -> bool {
        self.forget_expired(now);
        self.ended.push(number);
        let Some(ask) = self.list.iter_mut().find(|ask| ask.number == number && ask.answer == Answer::Waiting) else {
            return false;
        };
        ask.answer = if yes { Answer::Allowed } else { Answer::Denied };
        true
    }

    /// Ends every question (Stop assistants, Revoke, another level chosen).
    pub fn end_all(&mut self) {
        self.ended.extend(self.list.drain(..).map(|ask| ask.number));
    }

    /// Ends the questions a session asked: it is over, so nothing would come of a yes.
    pub fn end_session(&mut self, session: &str) {
        let ended = &mut self.ended;
        self.list.retain(|ask| {
            let its = ask.session == session;
            if its {
                ended.push(ask.number);
            }
            !its
        });
    }

    /// Ends the questions Live lock asked (turned off: they ask about nothing any more).
    pub fn end_live(&mut self) {
        let ended = &mut self.ended;
        self.list.retain(|ask| {
            let live = ask.why == Why::LiveLock;
            if live {
                ended.push(ask.number);
            }
            !live
        });
    }

    /// When the first of the open questions runs out of time: the loop wakes for it then.
    pub fn next_end(&self) -> Option<Instant> {
        self.list.iter().filter_map(|ask| ask.at.checked_add(ask.lasts)).min()
    }

    /// The questions whose notices are to come out of the window's list now, each once.
    pub fn take_ended(&mut self, now: Instant) -> Vec<u64> {
        self.forget_expired(now);
        let mut ended = std::mem::take(&mut self.ended);
        ended.sort_unstable();
        ended.dedup();
        ended
    }
}

/// Takes out of the window's list the notices of assistants' questions that were answered, ended
/// or ran out of time by `now`, and those that said an assistant has full control, once it is
/// over. Gives when the next question runs out. The one place that does it: the loop calls it at
/// every pass and wakes for the time it gives, whether the window is drawn or not, and a command
/// that ends a question calls it so that its reply already finds the list right.
pub(crate) fn settle_notices(state: &mut crate::home::HomeState, now: Instant) -> Option<Instant> {
    for number in state.mcp.take_ended_asks(now) {
        state.notices.settle(crate::outside::Waiting::Agent(number));
    }
    for words in state.mcp.take_withdrawn() {
        state.notices.withdraw_warning(&words);
    }
    state.mcp.next_ask_end()
}

/// How long a question is good for: two minutes, one for Live lock's; in a test copy, the
/// seconds `SOFTPRESENTER_CONFIRM_SECONDS` gives (1 to 600), for a test of a question running out.
fn lifetime(why: Why) -> Duration {
    let set = crate::testing_aids::var("SOFTPRESENTER_CONFIRM_SECONDS")
        .and_then(|seconds| seconds.trim().parse::<u64>().ok())
        .filter(|seconds| (1..=600).contains(seconds));
    match (set, why) {
        (Some(seconds), _) => Duration::from_secs(seconds),
        (None, Why::Irreversible) => VALID_FOR,
        (None, Why::LiveLock) => LIVE_VALID_FOR,
    }
}

/// What an assistant is told while its command waits on the person's answer in the window:
/// `needs_confirmation`, with the question and its token, in its data only.
fn needs_confirmation(token: &str, question: &str) -> Reply {
    let mut reply = Reply::refused(
        Code::NeedsConfirmation,
        format!(
            "SoftPresenter is asking the person at the computer, in its own window (Allow or Don't Allow): {question} Nothing was done yet. Once they have answered, send the same command again with confirm."
        ),
    );
    reply.data = json!({"confirm": {"token": token, "question": question}});
    reply
}

/// What a dry run of a command that would wait on the person's yes in the window answers: the
/// same code, with the question it would ask and no token; `asks_first` when `sp mcp` asks its own
/// question before it is sent too.
fn would_need_confirmation(question: &str, asks_first: bool) -> Reply {
    let before = if asks_first { " The person is asked first by this assistant's own question, too." } else { "" };
    let mut reply = Reply::refused(
        Code::NeedsConfirmation,
        format!(
            "Sent for real, this waits on the person's yes in SoftPresenter's own window (Allow or Don't Allow), which would ask: {question}{before} This was a dry run: nobody was asked, and nothing was done."
        ),
    );
    reply.data = json!({"confirm": {"question": question}, "asks_first": asks_first});
    reply
}

/// The refusal of a command the person said no to in the window.
pub const DENIED: &str =
    "The person said no in SoftPresenter's window, so nothing was done. Don't ask again unless they ask you to.";

/// The refusal of a command whose question named something that changed after it was asked.
pub const CHANGED: &str = "What the person was asked about has changed since (what is on the screens, or what it names), so nothing was done. Look at what is there now, then, if they still want it, send it again without confirm to ask them again.";

/// The refusal of a command sent with a token that is no open question about it.
pub const SPENT: &str = "That confirm token isn't good for this: it was used already, its time ran out, the person's answer ended it, or it was for other words. Nothing was done. Send the command again without confirm to ask again.";

/// The refusal of a command that needs the person's yes at a copy with no window to ask it in.
pub const NOBODY_TO_ASK: &str = "This needs the person's yes in SoftPresenter's window, and this SoftPresenter runs its screens only, with no window to ask in. Nothing was asked or done; it is done at the computer.";

/// Who asks, as a question names them: the name the assistant gave, quoted, or "An AI
/// assistant".
fn asker(who: Option<&Who>) -> String {
    let name = who.map(|who| who.client.trim()).unwrap_or_default();
    if name.is_empty() || name == "(unnamed)" {
        t("mcp.confirm.unnamed", "An AI assistant").to_owned()
    } else {
        format!("\u{201c}{name}\u{201d}")
    }
}

impl crate::App {
    /// Why an assistant's command of this kind needs the person's yes in this window, if it
    /// does: the window has a question for it (it can't be undone, or everyone watching the
    /// switcher's stream sees it at once), or Live lock is on and it
    /// changes the screens as Hold counts it (`App::changes_whats_up`).
    pub(crate) fn window_yes_needed(&self, kind: Kind, args: &[String]) -> Option<Why> {
        if crate::remote::asks::asks_in_window(args) {
            return Some(Why::Irreversible);
        }
        let live_lock = self.running.as_ref().is_some_and(|running| running.home_state.mcp.live_lock());
        (live_lock && self.changes_whats_up(kind, args) != super::policy::Changes::Nothing).then_some(Why::LiveLock)
    }

    /// The thing of a kind typed by its name, its number or its id, as it is found now: its name,
    /// and its id and revision (an item of a playlist, by the playlist's). `None` when nothing is
    /// found, or for a kind that isn't kept under an id.
    pub(super) fn thing_named(&self, of: crate::commands::catalog::Kind, typed: &str) -> Option<(String, String)> {
        use crate::commands::catalog::Kind as Of;
        use crate::control::revs::rev_of as rev;
        let state = self.running.as_ref().map(|running| &running.home_state);
        let pick = |things: Vec<(String, sp_model::Uuid, String)>| {
            let names: Vec<String> = things.iter().map(|(name, _, _)| name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = things.iter().map(|(_, id, _)| *id).collect();
            let at = crate::commands::ids::find("thing", &names, &ids, typed).ok()?;
            Some((names[at].clone(), format!("{}:{}", things[at].1, things[at].2)))
        };
        // Found inside something bigger: all of it stands for them.
        let inside = |tie: String| Some((typed.to_owned(), tie));
        match of {
            Of::Song => {
                let at = self.find_song_as_is(typed).ok()?;
                let song = self.show.presentations().get(at)?;
                Some((song.title.clone(), format!("{}:{}", song.id, crate::control::revs::song_rev(song))))
            }
            Of::Playlist => {
                let list = state?.services.list.get(self.playlist_at_for_cli(Some(typed)).ok()?)?;
                Some((list.name.clone(), format!("{}:{}", list.name, list.rev())))
            }
            Of::Item => {
                let list = state?.services.list.get(self.playlist_at_for_cli(None).ok()?)?;
                inside(format!("{}:{}", list.name, list.rev()))
            }
            Of::Theme => pick(self.themes.iter().map(|one| (one.name.clone(), one.id, rev(one))).collect()),
            Of::Screen => pick(state?.screens.iter().map(|one| (one.name.clone(), one.id, rev(one))).collect()),
            Of::Message => pick(state?.messages.iter().map(|one| (one.name.clone(), one.id, rev(one))).collect()),
            Of::Prop => pick(state?.props.iter().map(|one| (one.name.clone(), one.id, rev(one))).collect()),
            Of::Timer => pick(state?.timers.iter().map(|one| (one.name.clone(), one.id, rev(one))).collect()),
            Of::Macro => pick(state?.macros.iter().map(|one| (one.name.clone(), one.id, rev(one))).collect()),
            Of::Layout => pick(state?.stage_layouts.iter().map(|one| (one.name.clone(), one.id, rev(one))).collect()),
            Of::MediaPlaylist => {
                pick(state?.media_playlists.iter().map(|one| (one.name.clone(), one.id, rev(one))).collect())
            }
            Of::Media => {
                let bin = self.show.media();
                let item = bin.get(crate::control::find_media(bin, typed).ok()?)?;
                // Not kept in a saved form of its own: its whole state stands for it.
                Some((item.name.clone(), format!("{}:{}", item.id, rev(&format!("{item:?}")))))
            }
            Of::Library => pick(state?.libraries.iter().map(|one| (one.name.clone(), one.id, rev(one))).collect()),
            // A slide, an object, an arrangement or a group is in the song in front, or the song
            // named (tied too).
            Of::Slide | Of::Object | Of::Arrangement | Of::Group => {
                let at = match of {
                    Of::Group => self.group_song(),
                    _ => self.show.live().map_or(self.show.selected(), |at| at.presentation),
                };
                let song = self.show.presentations().get(at)?;
                inside(format!("in {}:{}", song.id, crate::control::revs::song_rev(song)))
            }
            Of::AudioPlaylist | Of::Track => {
                let audio = &state?.audio;
                let tie = format!("audio:{}", rev(audio));
                let track = sp_model::Uuid::parse_str(typed.trim()).ok().and_then(|id| audio.track(id));
                Some((track.map_or_else(|| typed.to_owned(), |track| track.name.clone()), tie))
            }
            Of::Version | Of::Template => inside(format!("themes:{}", rev(&self.themes))),
            // By its words: the number says nothing to a person.
            Of::Notice => {
                let id = typed.trim().parse::<u64>().ok()?;
                let notice = state?.notices.to_vec().into_iter().find(|notice| notice.id == id)?;
                let tie = format!("notice:{id}:{}", rev(&notice.text));
                Some((notice.text, tie))
            }
            _ => None,
        }
    }

    /// What the words name now, as their row finds each thing by name, number or id: each by its
    /// kind, id and revision (an item of a playlist by the playlist's), or the words themselves
    /// when nothing is found. What a Live lock question is tied to, beside the words and what
    /// would come of them (`App::outlook`): a song renamed so that the same words name another, or
    /// one edited, after the person's yes, is then `changed`.
    fn named_now(&self, args: &[String]) -> Vec<String> {
        use crate::commands::catalog::Param;
        // Words that don't read as the row's name nothing here: `App::outlook` ties the yes to
        // everything they may name.
        let Some((parsed, params)) = super::outlook::read_names(args) else { return Vec::new() };
        let named = parsed
            .spec
            .params
            .iter()
            .filter_map(|param| {
                let bare = match param {
                    Param::Optional(inner) => *inner,
                    other => other,
                };
                let &Param::Name { key, of } = bare else { return None };
                let typed = params.get(key)?.as_str()?;
                let found = self.thing_named(of, typed).map(|(_, tie)| tie);
                Some(format!("{key}={}", found.unwrap_or_else(|| format!("? {typed}"))))
            })
            .collect();
        // A lookup that found nothing noted its refusal: not this command's to say.
        crate::control::forget_noted();
        named
    }

    /// Before a Live lock question about a song, or after its yes: each song it names, or would
    /// open (an item's, a macro's step's), read again if its file changed outside, as carrying the
    /// command out does. Else the yes would be to the words as they were, and the file's would go
    /// up.
    fn read_named_again(&mut self, args: &[String]) {
        use crate::commands::catalog::{Kind as Of, Param};
        // One read again may do more than it did, and open others: looked at again, a few times.
        for _ in 0..crate::MAX_ACTION_CHAIN {
            let read = self.songs_opened(args).into_iter().filter(|at| self.freshen(*at, false)).count();
            if read == 0 {
                break;
            }
        }
        let Some((parsed, params)) = super::outlook::read_names(args) else { return };
        for param in parsed.spec.params {
            let bare = match param {
                Param::Optional(inner) => *inner,
                other => other,
            };
            if let &Param::Name { key, of: Of::Song } = bare
                && let Some(typed) = params.get(key).and_then(serde_json::Value::as_str)
                && let Ok(at) = self.find_song_as_is(typed)
            {
                self.freshen(at, false);
            }
        }
        crate::control::forget_noted();
    }

    /// The window's question for an assistant's command, worded from what it names now, and what
    /// the yes is tied to: what it names by id and revision, and the question; with whether it
    /// goes on without `--yes` once allowed. `Err` with the reply when there is nothing to ask
    /// about: a name that isn't found (the command's own refusal), no question at all, or, while
    /// Live lock is on, nothing that would change (a reply that is `ok`: Next at the end).
    fn window_question(
        &self,
        why: Why,
        args: &[String],
        who: Option<&Who>,
        reader: Reader,
    ) -> Result<(String, String, bool), Reply> {
        let name = asker(who);
        let asked = match why {
            Why::Irreversible => {
                let Some(ask) = crate::remote::asks::assistant_asks(self, args) else {
                    return Err(Reply::refused(Code::RefusedHere, super::policy::NOT_UNDOABLE));
                };
                let Some(target) = ask.target() else {
                    // Not found: refused as the command would be, and nothing is asked.
                    // (A Bible that isn't here is answered in the words below, not its plan's.)
                    let bible = args.first().is_some_and(|word| word.eq_ignore_ascii_case("bible"));
                    let mut checked = if bible {
                        self.dry_run_unplanned(args, None, false, reader)
                    } else {
                        self.dry_run(args, None, false, reader)
                    };
                    if let Some(fields) = checked.data.as_object_mut() {
                        fields.remove("dry_run");
                    }
                    return Err(if checked.ok {
                        Reply::refused(
                            Code::NotFound,
                            "SoftPresenter couldn't find what this names, so nothing was asked or done.",
                        )
                    } else {
                        checked
                    });
                };
                let revs: Vec<String> = [Rev::Song, Rev::Theme, Rev::Screen]
                    .into_iter()
                    .filter_map(|kind| self.rev_now(kind, target))
                    .map(|(_, rev)| rev)
                    .collect();
                let question =
                    tf("mcp.confirm.asks", "{name} asks: {question}", &[("name", &name), ("question", &ask.question)]);
                let seal = format!("{target}\n{}\n{question}", revs.join(","));
                (question, seal, ask.window_only())
            }
            Why::LiveLock => {
                // Words too long to show whole aren't asked about, so what is allowed is what was
                // shown.
                if args.iter().any(|word| word.chars().count() > SHOWN_MOST) {
                    return Err(Reply::refused(
                        Code::BadRequest,
                        format!(
                            "A word of this command is longer than {SHOWN_MOST} characters, too long to show whole in the question SoftPresenter asks in its window while Live lock is on; nothing was asked or done."
                        ),
                    ));
                }
                // What it would do, said as a volunteer knows it; refused, or with nothing to
                // change, it is answered as the command would be, and nobody is asked.
                let (mut said, mut tie) = match self.outlook(args, reader) {
                    Outlook::Ask { said, tie } => (said, tie),
                    Outlook::Answer(reply) => return Err(*reply),
                };
                // An assistant's `undo` takes back its own session's newest change: that one.
                if super::policy::first_word_is(args, "undo") {
                    let (what, when) = self.assistant_undo_asked(who.map(|who| who.id.as_str()))?;
                    said = tf("mcp.confirm.undo", "Undo {what}.", &[("what", &what)]);
                    tie = format!("{tie}\n{when}");
                }
                let question = tf(
                    "mcp.confirm.live",
                    "{name} asks to change what is on the screens: {command}",
                    &[("name", &name), ("command", &said)],
                );
                let seal = format!("{}\n{}\n{tie}\n{question}", json!(args), self.named_now(args).join("\n"));
                (question, seal, true)
            }
        };
        if crate::screens_only::on() {
            return Err(Reply::refused(Code::RefusedHere, NOBODY_TO_ASK));
        }
        Ok(asked)
    }

    /// The person's yes in this window for an assistant's command that needs one
    /// ([`App::window_yes_needed`]), asked last, once every other check has let it by: the words
    /// to carry out (with `--yes` once allowed, for a command that takes it), or the reply that
    /// it waits on a yes, was refused one, or names something that changed meanwhile. A question
    /// is tied to the session that sent it: a request with none is told to say hello again.
    pub(crate) fn window_yes(
        &mut self,
        kind: Kind,
        args: &[String],
        call: &McpCall,
        who: Option<&Who>,
        reader: Reader,
        now: Instant,
    ) -> Result<Vec<String>, Reply> {
        let Some(why) = self.window_yes_needed(kind, args) else { return Ok(args.to_vec()) };
        let Some(who) = who else { return Err(super::grant::no_session()) };
        if why == Why::LiveLock {
            self.read_named_again(args);
        }
        let (question, seal, window_only) = self.window_question(why, args, Some(who), reader)?;
        let words = crate::remote::asks::without_yes(args);
        let Some(running) = self.running.as_mut() else {
            return Err(Reply::refused(Code::NotReady, "SoftPresenter is still starting; try again in a moment."));
        };
        let state = &mut running.home_state;
        let met = state.mcp.meet_ask(&who.id, &words, &seal, &question, why, call.confirm.as_deref(), now);
        settle_notices(state, now);
        match met.map_err(Reply::failed)? {
            Met::Allowed if why == Why::Irreversible => {
                let mut words = words;
                if !window_only {
                    words.push("--yes".to_owned());
                }
                Ok(words)
            }
            Met::Allowed => Ok(args.to_vec()),
            Met::Ask { token, question, new } => {
                if let Some(number) = new {
                    state.notices.ask_for_agent(number, question.clone());
                    running.home_window.request_redraw();
                }
                Err(needs_confirmation(&token, &question))
            }
            Met::Denied => Err(Reply::refused(Code::RefusedAssistant, DENIED)),
            Met::Changed => Err(Reply::refused(Code::Changed, CHANGED)),
            Met::Spent => Err(Reply::refused(Code::RefusedAssistant, SPENT)),
        }
    }

    /// A dry run's answer for a command that would need the person's yes in this window:
    /// `needs_confirmation` with the question it would ask, and no token; nothing is asked. `None`
    /// for one that needs none.
    pub(crate) fn dry_run_window_yes(
        &self,
        kind: Kind,
        args: &[String],
        who: Option<&Who>,
        reader: Reader,
        asks_first: bool,
    ) -> Option<Reply> {
        let why = self.window_yes_needed(kind, args)?;
        let reply = match self.window_question(why, args, who, reader) {
            Ok((question, _, _)) => would_need_confirmation(&question, asks_first),
            // Nothing would change, so nobody would be asked: its plan says so.
            Err(answer) if answer.ok => return None,
            Err(refused) => refused,
        };
        Some(crate::control::dry::marked(reply, crate::control::dry::KIND))
    }

    /// The person's answer in the window to an assistant's question (the notice's keys, or
    /// `sp notices answer N agent:allow|agent:deny` at the computer). Its notice comes out.
    pub(crate) fn agent_answered(&mut self, number: u64, yes: bool) {
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let now = Instant::now();
        let open = state.mcp.answer_ask(number, yes, now);
        settle_notices(state, now);
        running.home_window.request_redraw();
        let said = match (open, yes) {
            (true, true) => "allowed in the window",
            (true, false) => "not allowed in the window",
            (false, _) => "answered after it had ended",
        };
        crate::applog::event("mcp", &format!("An assistant's question {number}: {said}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    /// Every thing a row Live lock asks for names (Hold's rows) is tied to its yes by id and
    /// revision (`named_now`), or is one its words say alone: listed here, each with why. What
    /// can't be undone is asked about as E6 asks, with its own tie.
    #[test]
    fn what_live_lock_asks_about_is_tied_to_the_yes() {
        use crate::commands::catalog::{CATALOG, Kind as Of, Param, Undo};
        let words_alone = [
            // A Bible reference names fixed words; a revision is a tie itself.
            Of::Reference,
            Of::Rev,
            // Named by the sound desk and by VoxLive, not by anything SoftPresenter renames.
            Of::Strip,
            Of::VoxLiveScreen,
            // A live value's path is its name: no command renames one.
            Of::Value,
            // Named by the camera or the network, by the box itself, and at the computer alone.
            Of::Input,
            Of::Room,
            Of::Source,
        ];
        let pinned = [
            Of::Song,
            Of::Playlist,
            Of::Item,
            Of::Theme,
            Of::Screen,
            Of::Message,
            Of::Prop,
            Of::Timer,
            Of::Macro,
            Of::Layout,
            Of::MediaPlaylist,
            Of::Media,
            Of::Library,
            Of::Slide,
            Of::Object,
            Of::Arrangement,
            Of::Group,
            Of::AudioPlaylist,
            Of::Track,
            Of::Version,
            Of::Template,
            Of::Notice,
        ];
        let held = |spec: &&crate::commands::catalog::Spec| {
            crate::mcp::outlook::asked_about(spec) && spec.undo != Undo::Irreversible
        };
        let mut loose = std::collections::BTreeSet::new();
        for spec in CATALOG.iter().filter(held) {
            for param in spec.params {
                let bare = match param {
                    Param::Optional(inner) => *inner,
                    other => other,
                };
                if let &Param::Name { key, of } = bare
                    && !pinned.contains(&of)
                    && !words_alone.contains(&of)
                {
                    loose.insert(format!("{of:?} ({}: {key})", spec.id));
                }
            }
        }
        assert!(loose.is_empty(), "named by words alone: {loose:#?}");
    }

    fn token_of(met: &Met) -> String {
        match met {
            Met::Ask { token, .. } => token.clone(),
            other => panic!("not asked: {other:?}"),
        }
    }

    /// A question is asked once for the same words, and its token is good once, for its
    /// session and its words, after the person allowed it, and only while what it named is as
    /// it was.
    #[test]
    fn a_token_is_good_once_for_its_session_and_words() {
        let mut asks = Asks::default();
        let now = Instant::now();
        let delete = words("song delete River");
        let ask = |asks: &mut Asks, confirm: Option<&str>| {
            asks.meet("s1", &delete, "seal", "Delete River?", Why::Irreversible, confirm, now).unwrap()
        };
        let first = ask(&mut asks, None);
        assert!(matches!(first, Met::Ask { new: Some(1), .. }), "{first:?}");
        let token = token_of(&first);
        // The same words again, unanswered: the same question, not a new notice.
        assert_eq!(
            ask(&mut asks, None),
            Met::Ask { token: token.clone(), question: "Delete River?".into(), new: None }
        );
        // Sent with its token before the person answered: still waiting.
        assert!(matches!(ask(&mut asks, Some(&token)), Met::Ask { new: None, .. }));
        // Another session, other words, or a made-up token: no good.
        assert_eq!(asks.meet("s2", &delete, "seal", "q", Why::Irreversible, Some(&token), now), Ok(Met::Spent));
        let other = words("song delete Stream");
        assert_eq!(asks.meet("s1", &other, "seal", "q", Why::Irreversible, Some(&token), now), Ok(Met::Spent));
        assert_eq!(ask(&mut asks, Some("made-up")), Met::Spent);
        assert!(asks.answer(1, true, now));
        assert_eq!(asks.take_ended(now), [1], "its notice comes out");
        assert_eq!(ask(&mut asks, Some(&token)), Met::Allowed);
        assert_eq!(ask(&mut asks, Some(&token)), Met::Spent, "used once");
        // Allowed, but what it named changed since.
        let again = token_of(&ask(&mut asks, None));
        assert!(asks.answer(2, true, now));
        let changed = asks.meet("s1", &delete, "another seal", "q", Why::Irreversible, Some(&again), now);
        assert_eq!(changed, Ok(Met::Changed));
        assert_eq!(ask(&mut asks, Some(&again)), Met::Spent);
    }

    /// A question about what is no longer so is out of the window as soon as the assistant sends
    /// its command again: with its token it is `Changed`, though nobody had answered yet; without,
    /// the new question takes its place.
    #[test]
    fn a_question_about_what_has_moved_since_ends() {
        let mut asks = Asks::default();
        let now = Instant::now();
        let next = words("next");
        let ask = |asks: &mut Asks, seal: &str, confirm: Option<&str>| {
            asks.meet("s1", &next, seal, "q", Why::LiveLock, confirm, now).unwrap()
        };
        let first = token_of(&ask(&mut asks, "on slide 2", None));
        assert_eq!(ask(&mut asks, "on slide 3", Some(&first)), Met::Changed, "waiting still, and moved");
        assert_eq!(asks.take_ended(now), [1]);
        assert!(!asks.answer(1, true, now), "a yes to it does nothing");
        asks.take_ended(now);
        ask(&mut asks, "on slide 3", None);
        assert!(matches!(ask(&mut asks, "on slide 4", None), Met::Ask { new: Some(3), .. }));
        assert_eq!(asks.take_ended(now), [2], "one question about the same words at a time");
        assert_eq!(asks.list.len(), 1);
    }

    /// Don't Allow ends a question; so does its time running out, and Stop assistants; each
    /// takes its notice out. Live lock's are good for less time, and end when it is turned off.
    #[test]
    fn deny_expiry_and_stop_end_a_question() {
        let mut asks = Asks::default();
        let now = Instant::now();
        let delete = words("song delete River");
        let token = token_of(&asks.meet("s1", &delete, "seal", "q", Why::Irreversible, None, now).unwrap());
        assert!(asks.answer(1, false, now));
        assert!(!asks.answer(1, true, now), "answered already");
        assert_eq!(asks.meet("s1", &delete, "seal", "q", Why::Irreversible, Some(&token), now), Ok(Met::Denied));
        assert_eq!(asks.meet("s1", &delete, "seal", "q", Why::Irreversible, Some(&token), now), Ok(Met::Spent));
        asks.take_ended(now);
        // Out of time, allowed or not.
        let token = token_of(&asks.meet("s1", &delete, "seal", "q", Why::Irreversible, None, now).unwrap());
        let late = now + VALID_FOR;
        assert!(!asks.answer(2, true, late), "out of time");
        assert_eq!(asks.meet("s1", &delete, "seal", "q", Why::Irreversible, Some(&token), late), Ok(Met::Spent));
        assert_eq!(asks.take_ended(late), [2]);
        let next = words("next");
        let live = token_of(&asks.meet("s1", &next, "seal", "q", Why::LiveLock, None, now).unwrap());
        let just_after = now + LIVE_VALID_FOR;
        assert_eq!(asks.meet("s1", &next, "seal", "q", Why::LiveLock, Some(&live), just_after), Ok(Met::Spent));
        asks.take_ended(just_after);
        // Turned off, Live lock's questions end; Stop ends them all.
        asks.meet("s1", &next, "seal", "q", Why::LiveLock, None, now).unwrap();
        asks.meet("s1", &delete, "seal", "q", Why::Irreversible, None, now).unwrap();
        asks.end_live();
        assert_eq!(asks.take_ended(now), [4]);
        asks.end_all();
        assert_eq!(asks.take_ended(now), [5]);
        assert!(asks.list.is_empty());
        // A session's goodbye ends its own, and leaves another's.
        asks.meet("s1", &delete, "seal", "q", Why::Irreversible, None, now).unwrap();
        asks.meet("s2", &delete, "seal", "q", Why::Irreversible, None, now).unwrap();
        asks.end_session("s1");
        assert_eq!(asks.take_ended(now), [6]);
        assert_eq!(asks.list.len(), 1);
    }

    /// A question nobody answers leaves the window's list when its time is up, with nothing
    /// drawn: the loop is told when that is, wakes for it, and takes the notice out.
    #[test]
    fn a_question_out_of_time_leaves_the_list_with_no_drawing() {
        let mut state = crate::home::HomeState::default();
        let now = Instant::now();
        let ask = |state: &mut crate::home::HomeState, line: &str, why, at| {
            let met = state.mcp.meet_ask("s1", &words(line), "seal", "q", why, None, at).unwrap();
            let Met::Ask { new: Some(number), question, .. } = met else { panic!("nothing asked for {line}") };
            state.notices.ask_for_agent(number, question);
            crate::outside::Waiting::Agent(number)
        };
        assert_eq!(settle_notices(&mut state, now), None, "nothing asked: nothing to wake for");
        let delete = ask(&mut state, "song delete River", Why::Irreversible, now);
        let next = ask(&mut state, "next", Why::LiveLock, now);
        let first = settle_notices(&mut state, now).expect("a time to wake at");
        assert_eq!(first, now + lifetime(Why::LiveLock), "the one that ends first");
        assert!(state.notices.asks_about(next) && state.notices.asks_about(delete));
        let shown = state.notices.shown();
        // The loop's pass at that time: one goes, the window has something new to show, and the
        // other's time is given.
        let second = settle_notices(&mut state, first).expect("the other's time");
        assert!(!state.notices.asks_about(next) && state.notices.asks_about(delete));
        assert_ne!(state.notices.shown(), shown, "the window is drawn for it");
        assert_eq!(second, now + lifetime(Why::Irreversible));
        assert_eq!(settle_notices(&mut state, second), None);
        assert!(!state.notices.asks_about(delete));
    }

    /// A session has at most a few questions open: a new one takes its oldest's place.
    #[test]
    fn a_session_keeps_a_few_questions_open() {
        let mut asks = Asks::default();
        let now = Instant::now();
        for n in 0..5 {
            let delete = words(&format!("song delete River{n}"));
            asks.meet("s1", &delete, "seal", "q", Why::Irreversible, None, now).unwrap();
        }
        asks.meet("s2", &words("song delete Stream"), "seal", "q", Why::Irreversible, None, now).unwrap();
        assert_eq!(asks.list.iter().filter(|ask| ask.session == "s1").count(), MOST_PER_SESSION);
        assert_eq!(asks.take_ended(now), [1, 2]);
        assert_eq!(format!("{asks:?}"), "Asks { open: 4, made: 6 }", "no token shown");
    }
}
