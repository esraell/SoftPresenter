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

/// Sends a reply, given what became of its pictures.
type Send = Box<dyn FnOnce(Refusals, Waited)>;

/// A reply waiting for pictures to be read.
pub(crate) struct Held {
    waiting: Vec<Uuid>,
    refused: Refusals,
    /// The picture it says is shown, if it does.
    shows: Option<Uuid>,
    until: Instant,
    send: Send,
}

impl Held {
    /// Notes that a picture couldn't be read, if this reply is about it.
    pub(crate) fn refused(&mut self, id: Uuid, problem: &str) {
        if self.waiting.contains(&id) && !self.refused.iter().any(|(told, _)| *told == id) {
            self.refused.push((id, problem.to_owned()));
        }
    }

    /// Sends the reply as it is, if it is about this picture being shown: a media playlist has gone on
    /// from it.
    pub(crate) fn wait_no_longer(&mut self, id: Uuid) {
        if self.shows == Some(id) {
            self.shows = None;
            self.waiting.clear();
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

    /// The reply, once it is known which couldn't be read. An error when none was added.
    pub(crate) fn reply(&self, refused: &[(Uuid, String)]) -> Result<Reply, String> {
        let mut added = Vec::new();
        let mut problems = self.problems.clone();
        for (name, reading) in &self.files {
            match refused.iter().find(|(id, _)| Some(*id) == *reading) {
                Some((_, problem)) => problems.push(named(name, problem)),
                None => added.push(name.clone()),
            }
        }
        if added.is_empty() {
            return Err(problems.join("\n"));
        }
        let mut text = match added.as_slice() {
            [one] => format!("Added {one} to the media bin."),
            many => format!("Added {} to the media bin: {}.", many.len(), many.join(", ")),
        };
        // The reply doesn't wait for a video, so its size isn't known yet.
        if added.iter().any(|name| crate::media::is_video(std::path::Path::new(name))) {
            text.push_str(
                " A video that is taller than it is wide is shown whole (scaling=fit); any other fills the screen.",
            );
        }
        for problem in &problems {
            text.push_str(&format!("\n{problem}"));
        }
        Ok(Reply::with(text, serde_json::json!({"added": added, "problems": problems})))
    }
}

/// A reason with the name of its file before it, unless it names it already.
pub(crate) fn named(name: &str, problem: &str) -> String {
    if problem.starts_with(&format!("{name}: ")) { problem.to_owned() } else { format!("{name}: {problem}") }
}

/// The reply to a command that shows a picture still being read, when it isn't waited for.
pub(crate) fn being_read() -> Reply {
    Reply::with(
        "The picture isn't shown yet: it is still being read. It goes on the screens as soon as it has been.",
        serde_json::json!({"media": "being_read"}),
    )
}

impl crate::App {
    /// Holds the reply to `media add` until its pictures have been read.
    pub(crate) fn hold_media_add(&mut self, added: Added, send: impl FnOnce(Reply) + 'static) {
        let waiting = added.files.iter().filter_map(|(_, reading)| *reading).collect();
        let send = move |refused: Refusals, _| send(added.reply(&refused).unwrap_or_else(Reply::failed));
        let until = Instant::now() + COMMAND_WAITS;
        self.held_adding.push(Held { waiting, refused: Vec::new(), shows: None, until, send: Box::new(send) });
    }

    /// Holds the reply to a command that shows a picture still being read, until it is known
    /// whether it could be: `reply` if it was.
    pub(crate) fn hold_picture_reply(&mut self, id: Uuid, reply: Reply, send: impl FnOnce(Reply) + 'static) {
        let send = move |refused: Refusals, waited| {
            send(match (refused.into_iter().next(), waited) {
                (Some((_, problem)), _) => Reply::failed(problem),
                (None, Waited::Read) => reply,
                (None, Waited::TooLong) => being_read(),
                (None, Waited::LetGo) => Reply::with(
                    "The picture isn't shown: before it had been read, something else was asked for or the media was \
                     cleared.",
                    serde_json::json!({"media": "not_shown"}),
                ),
            });
        };
        let until = Instant::now() + COMMAND_WAITS;
        self.held_adding.push(Held {
            waiting: vec![id],
            refused: Vec::new(),
            shows: Some(id),
            until,
            send: Box::new(send),
        });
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
            let waited = held.shows.map(|id| match asked {
                _ if live == Some(id) => Some(Waited::Read),
                Some((asked, late)) if asked == id => late.then_some(Waited::TooLong),
                _ => Some(Waited::LetGo),
            });
            if let Some(Some(waited)) = waited {
                (held.send)(held.refused, waited);
            } else if waited.is_none() && !held.waiting.iter().any(|id| self.bin_pictures.reading(*id)) {
                (held.send)(held.refused, Waited::Read);
            } else if quitting || now >= held.until {
                (held.send)(held.refused, Waited::TooLong);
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
        let reply = added.reply(&[(bad, "Bad.png: too large to open.".to_owned())]).unwrap();
        assert_eq!(reply.data["added"], serde_json::json!(["Clip.mp4", "Good.png"]));
        assert_eq!(reply.data["problems"].as_array().unwrap().len(), 2);
        assert!(reply.text.contains("taller than it is wide is shown whole"));
        assert!(reply.text.contains("Bad.png: too large to open.") && !reply.text.contains("Bad.png: Bad.png"));
        let mut none = Added::default();
        none.file("Bad.png".to_owned(), Some(bad));
        assert_eq!(none.reply(&[(bad, "it is damaged".to_owned())]).unwrap_err(), "Bad.png: it is damaged");
    }
}
