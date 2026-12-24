//! Replies about pictures being added to the media bin. A picture is read by the bin's readers
//! while the window goes on, so whether it could be is known only a moment after it was added:
//! the reply to `media add` waits for that. So does the reply to a command that shows one.

use std::time::{Duration, Instant};

use sp_model::Uuid;

use super::Reply;

/// How long the reply to `media add` waits: less than the command line waits for it.
const COMMAND_WAITS: Duration = Duration::from_secs(12);

/// Pictures that couldn't be added, with why.
type Refusals = Vec<(Uuid, String)>;

/// How the wait for a reply's pictures ended.
#[derive(Clone, Copy, PartialEq)]
enum Waited {
    /// All have been read, or refused.
    Read,
    /// Its time is up.
    TooLong,
    /// The picture to be shown isn't any more: something else was asked for, or a clear.
    LetGo,
}

/// What a command did besides showing the picture its reply waits for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Besides {
    Nothing,
    /// A macro's other steps.
    Steps,
    /// It started this media playlist, which goes on to its next.
    Plays(Uuid),
}

/// What became of a reply's pictures, for the one that sends it.
struct Ended {
    refused: Refusals,
    waited: Waited,
    /// Those not read yet as its time was up.
    reading: Vec<Uuid>,
    /// The command is done all the same: it did more than show the picture.
    done: bool,
    /// The state now, for a reply that tells it (`data.state`).
    state: Option<serde_json::Value>,
}

type Send = Box<dyn FnOnce(Ended)>;

/// A reply waiting for pictures to be read.
pub(crate) struct Held {
    waiting: Vec<Uuid>,
    refused: Refusals,
    /// The picture it says is shown, if it does.
    shows: Option<Uuid>,
    besides: Besides,
    until: Instant,
    /// Its reply tells the state after the change, as it is when it is sent.
    stated: bool,
    send: Send,
}

impl Held {
    /// Notes that a picture couldn't be read, if this reply is about it.
    pub(crate) fn refused(&mut self, id: Uuid, problem: &str) {
        if self.waiting.contains(&id) && !self.refused.iter().any(|(told, _)| *told == id) {
            self.refused.push((id, problem.to_owned()));
        }
    }

    /// Notes that a picture isn't shown now, if this reply says that it is. One about its being
    /// added goes on waiting: it stays in the bin, and is still being read.
    pub(crate) fn not_shown(&mut self, id: Uuid, why: &str) {
        if self.shows == Some(id) {
            self.refused(id, why);
        }
    }
}

/// What came of each file given to `media add`.
#[derive(Default)]
pub(crate) struct Added {
    /// The files added, by name, with the bin's item of a picture still being read.
    files: Vec<(String, Option<Uuid>)>,
    problems: Vec<String>,
}

impl Added {
    pub(crate) fn file(&mut self, name: String, reading: Option<Uuid>) {
        self.files.push((name, reading));
    }

    pub(crate) fn problem(&mut self, problem: String) {
        self.problems.push(problem);
    }

    /// Whether any picture is still being read.
    pub(crate) fn being_read(&self) -> bool {
        self.files.iter().any(|(_, reading)| reading.is_some())
    }

    /// The reply, once it is known which couldn't be read, or its time is up, with some still being
    /// read (`reading`). An error when none was added.
    pub(crate) fn reply(&self, refused: &[(Uuid, String)], reading: &[Uuid]) -> Result<Reply, String> {
        let (mut added, mut unread) = (Vec::new(), Vec::new());
        let mut problems = self.problems.clone();
        for (name, picture) in &self.files {
            if let Some((_, problem)) = refused.iter().find(|(id, _)| Some(*id) == *picture) {
                problems.push(named(name, problem));
                continue;
            }
            added.push(name.clone());
            if picture.is_some_and(|id| reading.contains(&id)) {
                unread.push(name.clone());
            }
        }
        if added.is_empty() {
            return Err(problems.join("\n"));
        }
        let mut text = match added.as_slice() {
            [one] => format!("Added {one} to the media bin."),
            many => format!("Added {} to the media bin: {}.", many.len(), many.join(", ")),
        };
        if !unread.is_empty() {
            text.push_str(&format!(
                "\nStill being read: {}. One that can't be read leaves the media bin again, and the window says why.",
                unread.join(", ")
            ));
        }
        // The reply doesn't wait for a video, so its size isn't known yet.
        if added.iter().any(|name| crate::media::is_video(std::path::Path::new(name))) {
            text.push_str(
                " A video that is taller than it is wide is shown whole (scaling=fit); any other fills the screen.",
            );
        }
        for problem in &problems {
            text.push_str(&format!("\n{problem}"));
        }
        Ok(Reply::with(text, serde_json::json!({"added": added, "being_read": unread, "problems": problems})))
    }
}

/// A reason with the name of its file before it, unless it names it already.
pub(crate) fn named(name: &str, problem: &str) -> String {
    if problem.starts_with(&format!("{name}: ")) { problem.to_owned() } else { format!("{name}: {problem}") }
}

/// The reply to a command that shows a picture still being read, when it isn't waited for.
pub(crate) fn being_read() -> Reply {
    Reply::with(
        "It isn't shown yet: it is still being read. It goes on the screens as soon as it has been.",
        serde_json::json!({"media": "being_read"}),
    )
}

/// The same, with what the command's own `reply` told beside its words; and with its words too,
/// where it did `more` ([`Besides`]).
pub(crate) fn still_read(reply: Reply, more: bool) -> Reply {
    let mut said = being_read();
    if more {
        return beside(reply, &said.text, "being_read");
    }
    carry(&mut said, reply, &[]);
    said
}

const LET_GO: &str =
    "The picture isn't shown: before it had been read, something else was asked for or the media was cleared.";

/// The reply of a command that did more, and whose picture isn't to go on the screens any more.
pub(crate) fn let_go(reply: Reply) -> Reply {
    beside(reply, LET_GO, "not_shown")
}

/// The reply of a command that did more: that its picture isn't on the screens comes first, as a
/// script may look no further, then the command's own words. `media` says it as data.
fn beside(mut reply: Reply, picture: &str, media: &str) -> Reply {
    reply.text = format!("Done, but not all of it is on the screens. {picture}\n{}", reply.text);
    reply.put("media", serde_json::json!(media));
    reply
}

/// Puts in a late reply what the command's `first` one told and it doesn't (`data.changed`): but
/// of the things changed, not the pictures that couldn't be read, which are gone again.
fn carry(late: &mut Reply, first: Reply, refused: &[(Uuid, String)]) {
    let serde_json::Value::Object(first) = first.data else { return };
    for (key, mut value) in first {
        if late.data.get(&key).is_some() {
            continue;
        }
        if key == "changed"
            && let Some(things) = value.as_array_mut()
        {
            let gone = |thing: &serde_json::Value| {
                thing["id"].as_str().is_some_and(|id| refused.iter().any(|(refused, _)| refused.to_string() == id))
            };
            things.retain(|thing| !gone(thing));
        }
        late.put(&key, value);
    }
}

/// A reply with the state as it is now in place of the one it had.
fn told(mut reply: Reply, state: Option<serde_json::Value>) -> Reply {
    if let Some(state) = state {
        reply.put("state", state);
    }
    reply
}

/// The reply to a command that showed a picture still being read, once it is known what became of
/// it.
fn picture_reply(reply: Reply, ended: Ended) -> Reply {
    let Ended { refused, waited, done, state, .. } = ended;
    let problem = refused.into_iter().next().map(|(_, problem)| problem);
    let reply = match (problem, waited) {
        (Some(problem), _) if done => beside(reply, &problem, "not_read"),
        (Some(problem), _) => return Reply::failed(problem),
        (None, Waited::Read) => reply,
        (None, Waited::TooLong) => still_read(reply, done),
        (None, Waited::LetGo) if done => let_go(reply),
        // (Nothing of what the command's own reply told: it isn't so any more.)
        (None, Waited::LetGo) => Reply::with(LET_GO, serde_json::json!({"media": "not_shown"})),
    };
    told(reply, state)
}

impl crate::App {
    /// Holds the reply to `media add` until its pictures have been read: what `first`, the reply
    /// as it would be now, told beside its words is told then. `stated`: with the state then.
    pub(crate) fn hold_media_add(
        &mut self,
        added: Added,
        first: Reply,
        stated: bool,
        send: impl FnOnce(Reply) + 'static,
    ) {
        let waiting = added.files.iter().filter_map(|(_, reading)| *reading).collect();
        let send = move |ended: Ended| {
            send(match added.reply(&ended.refused, &ended.reading) {
                Ok(mut late) => {
                    carry(&mut late, first, &ended.refused);
                    told(late, ended.state)
                }
                Err(problem) => Reply::failed(problem),
            });
        };
        let until = Instant::now() + COMMAND_WAITS;
        let send = Box::new(send);
        let besides = Besides::Nothing;
        self.held_adding.push(Held { waiting, refused: Vec::new(), shows: None, besides, until, stated, send });
    }

    /// What the command just carried out did besides asking for this picture.
    pub(crate) fn did_besides(&self, args: &[String], picture: Uuid) -> Besides {
        if crate::commands::resolve::resolve(args).is_some_and(|parsed| parsed.spec.id == "macro.run") {
            return Besides::Steps;
        }
        let shows = |at: usize| self.show.media().get(at).is_some_and(|item| item.id == picture);
        let cycle = self.media_cycle.as_ref().filter(|cycle| shows(cycle.shown));
        cycle.map_or(Besides::Nothing, |cycle| Besides::Plays(cycle.playlist))
    }

    /// Holds the reply to a command that shows a picture still being read, until it is known
    /// whether it could be. `stated`: with the state then.
    pub(crate) fn hold_picture_reply(
        &mut self,
        id: Uuid,
        reply: Reply,
        besides: Besides,
        stated: bool,
        send: impl FnOnce(Reply) + 'static,
    ) {
        let send = move |ended: Ended| send(picture_reply(reply, ended));
        let until = Instant::now() + COMMAND_WAITS;
        let (waiting, shows, send) = (vec![id], Some(id), Box::new(send));
        self.held_adding.push(Held { waiting, refused: Vec::new(), shows, besides, until, stated, send });
    }

    /// Sends the replies whose pictures have all been read, or whose time is up (all of them as
    /// the app quits: a picture not read yet is in the bin, and is read when the app starts
    /// again). Says when to look again.
    pub(crate) fn answer_adding(&mut self, quitting: bool) -> Option<Instant> {
        let now = Instant::now();
        let live = self.show.live_media().and_then(|at| self.show.media().get(at)).map(|item| item.id);
        let asked = self.asked_picture().map(|asked| (asked.id, asked.late()));
        for held in std::mem::take(&mut self.held_adding) {
            // The picture asked for on the screens: up, waited for still (late, its reply says so), or let go.
            let waited = match held.shows {
                Some(id) if live == Some(id) => Some(Waited::Read),
                Some(id) => match asked {
                    Some((asked, late)) if asked == id => late.then_some(Waited::TooLong),
                    _ => Some(Waited::LetGo),
                },
                None => (!held.waiting.iter().any(|id| self.bin_pictures.reading(*id))).then_some(Waited::Read),
            };
            let waited = waited.or((quitting || now >= held.until).then_some(Waited::TooLong));
            if let Some(waited) = waited {
                let done = match held.besides {
                    Besides::Nothing => false,
                    Besides::Steps => true,
                    Besides::Plays(id) => self.media_cycle.as_ref().is_some_and(|cycle| cycle.playlist == id),
                };
                let state = held.stated.then(|| self.state_now());
                let reading = held.waiting.into_iter().filter(|id| self.bin_pictures.reading(*id)).collect();
                (held.send)(Ended { refused: held.refused, waited, reading, done, state });
            } else {
                self.held_adding.push(held);
            }
        }
        self.held_adding.iter().map(|held| held.until).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A macro is done though its picture can't be read, was let go for another or is still being
    /// read: its reply keeps what it told, so that nobody runs it again, and says so of the
    /// picture. A command that only shows the picture did nothing then.
    #[test]
    fn a_command_that_did_more_than_show_a_picture_is_done_without_it() {
        let first = || Reply::with("Ran the macro Opening.", serde_json::json!({"did_nothing": [1], "changed": [2]}));
        let damaged = || Some("Bad.png: the file is damaged.".to_owned());
        let ended = |problem: Option<String>, waited, done, state: Option<i32>| Ended {
            refused: problem.map(|problem| (Uuid::new_v4(), problem)).into_iter().collect(),
            waited,
            reading: Vec::new(),
            done,
            state: state.map(|state| serde_json::json!(state)),
        };
        for (problem, waited, word) in [
            (damaged(), Waited::Read, "not_read"),
            (None, Waited::LetGo, "not_shown"),
            (None, Waited::TooLong, "being_read"),
        ] {
            let done = picture_reply(first(), ended(problem.clone(), waited, true, Some(3)));
            assert!(done.ok && done.text.starts_with("Done, but not all of it is on the screens. "), "{word}");
            assert!(done.text.ends_with("\nRan the macro Opening."), "{word}: {}", done.text);
            assert_eq!(done.data, serde_json::json!({"did_nothing": [1], "changed": [2], "media": word, "state": 3}));
            let alone = picture_reply(first(), ended(problem, waited, false, Some(3)));
            assert!(!alone.text.contains("Ran the macro") && alone.ok == (word != "not_read"), "{word}");
        }
        let whole = picture_reply(first(), ended(None, Waited::Read, true, None));
        assert_eq!((whole.text.as_str(), &whole.data["media"]), ("Ran the macro Opening.", &serde_json::Value::Null));
    }

    /// One not read yet when the reply's time is up may still leave the bin: it says so.
    #[test]
    fn a_reply_whose_time_is_up_names_what_is_still_being_read() {
        let (quick, slow) = (Uuid::new_v4(), Uuid::new_v4());
        let mut added = Added::default();
        added.file("Quick.png".to_owned(), Some(quick));
        added.file("Slow.png".to_owned(), Some(slow));
        let mut late = added.reply(&[], &[slow]).unwrap();
        assert!(late.text.contains("\nStill being read: Slow.png. "), "{}", late.text);
        assert_eq!(late.data["being_read"], serde_json::json!(["Slow.png"]));
        // What the first reply said of it is over once it has been read.
        let first = added.reply(&[], &[quick, slow]).unwrap();
        carry(&mut late, first, &[]);
        assert_eq!(late.data["being_read"], serde_json::json!(["Slow.png"]));
    }

    /// Some added and some not: each file not added says why, and a file whose picture couldn't
    /// be read isn't among those added.
    #[test]
    fn a_reply_names_what_came_in_and_what_did_not() {
        let (good, bad) = (Uuid::new_v4(), Uuid::new_v4());
        let mut added = Added::default();
        added.file("Clip.mp4".to_owned(), None);
        assert!(!added.being_read(), "a video's reply doesn't wait");
        added.file("Good.png".to_owned(), Some(good));
        added.file("Bad.png".to_owned(), Some(bad));
        added.problem("Notes.txt isn't a picture or video (songs come in with song import).".to_owned());
        assert!(added.being_read());
        let reply = added.reply(&[(bad, "Bad.png: too large to open.".to_owned())], &[]).unwrap();
        assert_eq!(reply.data["added"], serde_json::json!(["Clip.mp4", "Good.png"]));
        assert_eq!(reply.data["problems"].as_array().unwrap().len(), 2);
        assert_eq!(reply.data["being_read"], serde_json::json!([]));
        assert!(!reply.text.contains("Still being read"));
        assert!(reply.text.contains("taller than it is wide is shown whole"));
        assert!(reply.text.contains("Bad.png: too large to open.") && !reply.text.contains("Bad.png: Bad.png"));
        // What the command's first reply told beside its words is told too, but for the picture
        // that is gone again, and the state is the one now.
        let mut late = reply;
        let changed = serde_json::json!([{"kind": "media", "id": good}, {"kind": "media", "id": bad}]);
        let first = Reply::with("", serde_json::json!({"added": ["Bad.png"], "changed": changed, "state": 1}));
        carry(&mut late, first, &[(bad, String::new())]);
        let late = told(late, Some(serde_json::json!(2)));
        assert_eq!(late.data["added"], serde_json::json!(["Clip.mp4", "Good.png"]));
        assert_eq!(late.data["changed"], serde_json::json!([{"kind": "media", "id": good}]));
        assert_eq!(late.data["state"], 2);
        let mut none = Added::default();
        none.file("Bad.png".to_owned(), Some(bad));
        assert_eq!(none.reply(&[(bad, "it is damaged".to_owned())], &[]).unwrap_err(), "Bad.png: it is damaged");
    }
}
