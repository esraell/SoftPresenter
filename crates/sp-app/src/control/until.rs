//! `until CONDITION [--timeout SECONDS]`: one request the app answers when something holds (a
//! job done, a track or video playing or at a point, a screen's health, a connection up or
//! down), or refuses with `timeout` (exit 7) when its time is up. Over the command socket the
//! app holds the reply meanwhile, as for `status --wait`, so a script asks once instead of
//! asking again and again; `sp CMD --wait` waits for its job this way.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Incoming, Reply, ReplyTo};
use crate::commands::codes::Code;

/// The longest an `until` waits, in seconds; `sp --wait` asks again while its job goes on.
pub const MOST: f64 = 60.0;

/// How long one waits when it doesn't say.
pub const DEFAULT: f64 = 30.0;

/// How often a condition the app isn't told of at once (a screen's health, a connection, a
/// track's position) is looked at again while it is waited for.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// Where a track or video is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Play {
    Playing,
    Paused,
    Stopped,
    /// Playing or paused at this many seconds in, or later.
    At(f64),
}

/// A connection waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    VoxLive,
    TimelyChurch,
    Canva,
    /// Remote Control listening.
    Remote,
}

/// What is waited for.
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// A background job (`job N`) done, well or not.
    Job(u64),
    Audio(Play),
    Video(Play),
    /// A screen, by name, in this health (`good`, `starting`, `off`, `trouble`).
    Screen {
        screen: String,
        health: &'static str,
    },
    Link {
        link: Link,
        up: bool,
    },
}

/// An `until` as asked: what, its words (for the reply), and how long it may wait.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub condition: Condition,
    pub words: String,
    pub timeout: Duration,
}

/// What the thing waited for is now.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    /// `Some(done)`; `None`: this run has no such job.
    Job(Option<bool>),
    Play {
        loaded: bool,
        playing: bool,
        seconds: f64,
    },
    Health(&'static str),
    Up(bool),
}

impl Seen {
    /// As a reply's `data.now` gives it.
    fn json(&self) -> Value {
        match self {
            Seen::Job(done) => json!({"done": done}),
            Seen::Play { loaded, playing, seconds } => {
                json!({"loaded": loaded, "playing": playing, "seconds": (seconds * 1000.0).round() / 1000.0})
            }
            Seen::Health(word) => json!({"health": word}),
            Seen::Up(up) => json!({"connected": up}),
        }
    }
}

const USAGE: &str = "until job N | audio|video playing|paused|stopped|at SECONDS | screen NAME good|starting|off|trouble | voxlive|timelychurch|canva|remote connected|disconnected  [--timeout SECONDS]";

/// The `until` these words ask for; `None` when they are another command.
pub fn until_of(args: &[String]) -> Option<Result<Asked, String>> {
    if !args.first().is_some_and(|word| word.eq_ignore_ascii_case("until")) {
        return None;
    }
    Some(parse(&args[1..]))
}

/// How long an `until` may wait, for the socket to give the app that long to answer; `None`
/// for any other command, or one asked wrongly (answered at once).
pub fn wait_of(args: &[String]) -> Option<Duration> {
    until_of(args).and_then(Result::ok).map(|asked| asked.timeout)
}

fn parse(words: &[String]) -> Result<Asked, String> {
    let mut timeout = DEFAULT;
    let mut rest: Vec<String> = Vec::new();
    let mut at = 0;
    while at < words.len() {
        if words[at] == "--timeout" {
            let seconds = words.get(at + 1).and_then(|word| word.parse::<f64>().ok());
            match seconds {
                Some(seconds) if (0.0..=MOST).contains(&seconds) => timeout = seconds,
                Some(seconds) if seconds.is_finite() => {
                    return Err(format!("A wait is 0 to {MOST} seconds, not {seconds}."));
                }
                _ => return Err(USAGE.to_owned()),
            }
            at += 2;
        } else {
            rest.push(words[at].clone());
            at += 1;
        }
    }
    let lower: Vec<String> = rest.iter().map(|word| word.to_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    let play = |words: &[&str]| -> Result<Play, String> {
        match words {
            ["playing"] => Ok(Play::Playing),
            ["paused"] => Ok(Play::Paused),
            ["stopped"] => Ok(Play::Stopped),
            ["at", seconds] => match seconds.parse::<f64>() {
                Ok(seconds) if seconds.is_finite() && seconds >= 0.0 => Ok(Play::At(seconds)),
                _ => Err(USAGE.to_owned()),
            },
            _ => Err(USAGE.to_owned()),
        }
    };
    let condition = match lower.as_slice() {
        ["job", number] | ["job", number, "done"] => Condition::Job(number.parse().map_err(|_| USAGE.to_owned())?),
        ["audio" | "track", more @ ..] => Condition::Audio(play(more)?),
        ["video", more @ ..] => Condition::Video(play(more)?),
        ["screen", .., last] if rest.len() > 2 => {
            let health = match *last {
                "good" => "good",
                "starting" => "starting",
                "off" => "off",
                "trouble" => "trouble",
                _ => return Err(USAGE.to_owned()),
            };
            Condition::Screen { screen: rest[1..rest.len() - 1].join(" "), health }
        }
        [what, state] => {
            let link = match *what {
                "voxlive" => Link::VoxLive,
                "timelychurch" => Link::TimelyChurch,
                "canva" => Link::Canva,
                "remote" => Link::Remote,
                _ => return Err(USAGE.to_owned()),
            };
            let up = match *state {
                "connected" | "on" | "up" => true,
                "disconnected" | "off" | "down" => false,
                _ => return Err(USAGE.to_owned()),
            };
            Condition::Link { link, up }
        }
        _ => return Err(USAGE.to_owned()),
    };
    Ok(Asked { condition, words: rest.join(" "), timeout: Duration::from_secs_f64(timeout) })
}

/// Whether the condition holds for what is now.
pub fn holds(condition: &Condition, seen: &Seen) -> bool {
    match (condition, seen) {
        (Condition::Job(_), Seen::Job(done)) => *done == Some(true),
        (Condition::Audio(play) | Condition::Video(play), Seen::Play { loaded, playing, seconds }) => match play {
            Play::Playing => *loaded && *playing,
            Play::Paused => *loaded && !*playing,
            Play::Stopped => !*loaded,
            Play::At(at) => *loaded && *seconds >= *at,
        },
        (Condition::Screen { health, .. }, Seen::Health(now)) => health == now,
        (Condition::Link { up, .. }, Seen::Up(now)) => up == now,
        _ => false,
    }
}

/// When to look at a held condition again: a job is looked at once something has happened (its
/// end is an event); a track playing towards its point, when it would reach it; anything else
/// every [`LOOK_EVERY`].
fn look_again(condition: &Condition, seen: &Seen, now: Instant) -> Option<Instant> {
    match (condition, seen) {
        (Condition::Job(_), _) => None,
        (
            Condition::Audio(Play::At(at)) | Condition::Video(Play::At(at)),
            Seen::Play { playing: true, seconds, .. },
        ) if at > seconds => Some(now + Duration::from_secs_f64(at - seconds).min(LOOK_EVERY)),
        _ => Some(now + LOOK_EVERY),
    }
}

/// An `until` the app holds over the command socket.
pub struct Held {
    reply: ReplyTo,
    asked: Asked,
    from: Instant,
    until: Instant,
}

fn seconds_of(duration: Duration) -> String {
    let seconds = duration.as_secs_f64();
    if seconds.fract() == 0.0 { format!("{seconds:.0}") } else { format!("{seconds:.1}") }
}

/// The reply once the condition holds (`met`), or when its time is up: `data.until` its words,
/// `data.met`, `data.waited_ms` and `data.now`, what the thing is now.
fn answer(asked: &Asked, seen: &Seen, met: bool, waited: Duration) -> Reply {
    let data = json!({
        "until": asked.words,
        "met": met,
        "waited_ms": waited.as_millis() as u64,
        "now": seen.json(),
    });
    if met {
        let text = crate::i18n::tf(
            "control.until.met",
            "{condition}: yes, after {seconds} s.",
            &[("condition", &asked.words), ("seconds", &seconds_of(waited))],
        );
        Reply::with(text, data)
    } else {
        let text = crate::i18n::tf(
            "control.until.timeout",
            "{condition}: not within {seconds} s.",
            &[("condition", &asked.words), ("seconds", &seconds_of(asked.timeout))],
        );
        Reply { data, ..Reply::refused(Code::Timeout, text) }
    }
}

impl crate::App {
    /// What the thing an `until` waits for is now; an error when it names nothing there is
    /// (a screen by a name no screen has).
    fn seen_now(&self, condition: &Condition) -> Result<Seen, String> {
        let state = self.running.as_ref().map(|r| &r.home_state);
        Ok(match condition {
            Condition::Job(job) => {
                Seen::Job(self.jobs.iter().find(|(have, _)| have == job).map(|(_, how)| how.is_some()))
            }
            Condition::Audio(_) => {
                let playing = state.map(|s| s.audio_playing);
                Seen::Play {
                    loaded: playing.is_some_and(|p| p.track.is_some()),
                    playing: playing.is_some_and(|p| p.track.is_some() && !p.paused),
                    seconds: playing.map_or(0.0, |p| p.position.as_secs_f64()),
                }
            }
            Condition::Video(_) => {
                let video = state.and_then(|s| s.video_live.as_ref());
                Seen::Play {
                    loaded: video.is_some(),
                    playing: video.is_some_and(|v| v.playing),
                    seconds: video.map_or(0.0, |v| v.position.max(0.0)),
                }
            }
            Condition::Screen { screen, .. } => {
                let screens = state.map(|s| s.screens.as_slice()).unwrap_or_default();
                let names: Vec<String> = screens.iter().map(|s| s.name.clone()).collect();
                let at = super::find("screen", &names, screen)?;
                let id = screens[at].id;
                let health = self.screen_health.iter().find(|(have, _)| *have == id).map(|(_, h)| h.state.word());
                Seen::Health(health.unwrap_or("off"))
            }
            Condition::Link { link, .. } => Seen::Up(match link {
                Link::VoxLive => self.voxlive.status == crate::voxlive::Status::Connected,
                Link::TimelyChurch => self.timelychurch.connected(),
                Link::Canva => self.canva.status == crate::canva::Status::Connected,
                Link::Remote => self.remote.shared().is_some(),
            }),
        })
    }

    /// The reply to an `until` whose condition holds or whose time is up. A job's is the job's
    /// own (`job N`), with `met`, so `sp --wait` prints how it went.
    fn until_reply(&self, asked: &Asked, seen: &Seen, met: bool, waited: Duration) -> Reply {
        let mut reply = answer(asked, seen, met, waited);
        if let (Condition::Job(job), true) = (&asked.condition, met)
            && let Ok(mut done) = self.ctl_job(&["job".to_owned(), job.to_string()])
        {
            done.put("until", json!(asked.words));
            done.put("met", json!(true));
            done.put("waited_ms", json!(waited.as_millis() as u64));
            reply = done;
        } else if let Condition::Job(job) = &asked.condition {
            reply.put("job", json!(job));
            reply.put("run", json!(self.run_word));
            reply.put("done", json!(false));
        }
        reply
    }

    /// `until …` carried out at once: answered if it holds now, else refused with `timeout`
    /// (the command socket holds it first, `hold_until`; a page's or an assistant's is answered
    /// at once).
    pub(crate) fn ctl_until(&self, args: &[String]) -> Result<Reply, String> {
        let asked = until_of(args).unwrap_or_else(|| Err(USAGE.to_owned()))?;
        if let Condition::Job(job) = asked.condition
            && !self.jobs.iter().any(|(have, _)| *have == job)
        {
            return self.ctl_job(&["job".to_owned(), job.to_string()]);
        }
        let seen = self.seen_now(&asked.condition)?;
        let met = holds(&asked.condition, &seen);
        Ok(self.until_reply(&asked, &seen, met, Duration::ZERO))
    }

    /// Holds an `until` from the command socket whose condition doesn't hold yet, for
    /// `answer_untils` to answer. Anything else is given back, to be carried out now (and an
    /// `until` that holds, names nothing, or may not wait, answered at once).
    pub(crate) fn hold_until(&mut self, incoming: Incoming) -> Option<Incoming> {
        let Some(Ok(asked)) = until_of(&incoming.request.args) else { return Some(incoming) };
        if asked.timeout.is_zero() {
            return Some(incoming);
        }
        match self.seen_now(&asked.condition) {
            Ok(Seen::Job(None)) | Err(_) => return Some(incoming),
            Ok(seen) if holds(&asked.condition, &seen) => return Some(incoming),
            Ok(_) => {}
        }
        let from = Instant::now();
        self.untils.push(Held { reply: incoming.reply, until: from + asked.timeout, asked, from });
        None
    }

    /// Answers each held `until` whose condition holds now, or whose time is up (`all`: every
    /// one, as the app quits), and says when to look again, for the event loop to wake then.
    pub(crate) fn answer_untils(&mut self, all: bool) -> Option<Instant> {
        if self.untils.is_empty() {
            return None;
        }
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        for held in std::mem::take(&mut self.untils) {
            let seen = self.seen_now(&held.asked.condition);
            let met = seen.as_ref().is_ok_and(|seen| holds(&held.asked.condition, seen));
            let reply = match seen {
                Err(problem) => Some(Reply::refused(Code::NotFound, problem)),
                Ok(seen) if met || all || held.until <= now => {
                    Some(self.until_reply(&held.asked, &seen, met, now.saturating_duration_since(held.from)))
                }
                Ok(seen) => {
                    let again =
                        look_again(&held.asked.condition, &seen, now).map_or(held.until, |at| at.min(held.until));
                    next = Some(next.map_or(again, |next| next.min(again)));
                    None
                }
            };
            match reply {
                Some(reply) => {
                    let _ = held.reply.send(reply);
                }
                None => self.untils.push(held),
            }
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn each_condition_is_read_from_its_words() {
        let asked = |line: &str| until_of(&words(line)).expect("an until").expect("read");
        assert_eq!(asked("until job 4").condition, Condition::Job(4));
        assert_eq!(asked("until job 4 done").timeout, Duration::from_secs(30));
        assert_eq!(asked("until audio at 12.5 --timeout 5").condition, Condition::Audio(Play::At(12.5)));
        assert_eq!(asked("until audio at 12.5 --timeout 5").timeout, Duration::from_secs(5));
        assert_eq!(asked("until audio at 12.5 --timeout 5").words, "audio at 12.5");
        assert_eq!(asked("until track stopped").condition, Condition::Audio(Play::Stopped));
        assert_eq!(asked("until video playing").condition, Condition::Video(Play::Playing));
        assert_eq!(
            asked("until screen Main Hall good").condition,
            Condition::Screen { screen: "Main Hall".to_owned(), health: "good" }
        );
        assert_eq!(asked("until voxlive connected").condition, Condition::Link { link: Link::VoxLive, up: true });
        assert_eq!(asked("until remote off").condition, Condition::Link { link: Link::Remote, up: false });
        assert!(until_of(&words("status")).is_none());
        for wrong in [
            "until",
            "until job x",
            "until audio louder",
            "until audio at -1",
            "until screen good",
            "until screen Main bright",
            "until nothing connected",
            "until job 4 --timeout",
            "until job 4 --timeout 61",
        ] {
            assert!(until_of(&words(wrong)).expect("an until").is_err(), "{wrong}");
        }
        assert_eq!(wait_of(&words("until job 4 --timeout 60")), Some(Duration::from_secs(60)));
        assert_eq!(wait_of(&words("until job x")), None);
    }

    #[test]
    fn a_condition_holds_only_for_what_it_names() {
        let play = |loaded, playing, seconds| Seen::Play { loaded, playing, seconds };
        assert!(holds(&Condition::Job(1), &Seen::Job(Some(true))));
        assert!(!holds(&Condition::Job(1), &Seen::Job(Some(false))));
        assert!(!holds(&Condition::Job(1), &Seen::Job(None)));
        let audio = Condition::Audio;
        assert!(holds(&audio(Play::Playing), &play(true, true, 3.0)));
        assert!(!holds(&audio(Play::Playing), &play(true, false, 3.0)));
        assert!(holds(&audio(Play::Paused), &play(true, false, 3.0)));
        assert!(holds(&audio(Play::Stopped), &play(false, false, 0.0)));
        assert!(!holds(&audio(Play::Stopped), &play(true, false, 0.0)));
        assert!(holds(&Condition::Video(Play::At(10.0)), &play(true, true, 10.0)));
        assert!(!holds(&Condition::Video(Play::At(10.0)), &play(true, true, 9.9)));
        assert!(!holds(&Condition::Video(Play::At(0.0)), &play(false, false, 0.0)), "nothing loaded is at no point");
        let screen = Condition::Screen { screen: "Main".to_owned(), health: "trouble" };
        assert!(holds(&screen, &Seen::Health("trouble")));
        assert!(!holds(&screen, &Seen::Health("good")));
        let down = Condition::Link { link: Link::Canva, up: false };
        assert!(holds(&down, &Seen::Up(false)));
        assert!(!holds(&down, &Seen::Up(true)));
        assert!(!holds(&down, &Seen::Health("good")), "what is seen of another kind never holds");
    }

    #[test]
    fn a_track_is_looked_at_again_when_it_would_reach_its_point() {
        let now = Instant::now();
        let at = |seconds| Seen::Play { loaded: true, playing: true, seconds };
        let condition = Condition::Audio(Play::At(10.0));
        let soon = look_again(&condition, &at(9.9), now).expect("a look");
        assert!(soon <= now + Duration::from_millis(101) && soon >= now + Duration::from_millis(99));
        assert_eq!(look_again(&condition, &at(2.0), now), Some(now + LOOK_EVERY));
        assert_eq!(look_again(&Condition::Job(3), &Seen::Job(Some(false)), now), None);
        let remote = Condition::Link { link: Link::Remote, up: true };
        assert_eq!(look_again(&remote, &Seen::Up(false), now), Some(now + LOOK_EVERY));
    }

    #[test]
    fn its_reply_says_whether_it_held_and_what_is_now() {
        let asked = until_of(&words("until audio playing --timeout 2")).expect("until").expect("read");
        let seen = Seen::Play { loaded: false, playing: false, seconds: 0.0 };
        let late = crate::i18n::with_language(crate::i18n::Language::English, || {
            answer(&asked, &seen, false, Duration::from_secs(2))
        });
        assert!(!late.ok);
        assert_eq!(late.code.as_deref(), Some("timeout"));
        assert_eq!(late.text, "audio playing: not within 2 s.");
        assert_eq!(late.data["met"], false);
        assert_eq!(late.data["now"]["loaded"], false);
        let playing = Seen::Play { loaded: true, playing: true, seconds: 0.25 };
        let met = crate::i18n::with_language(crate::i18n::Language::English, || {
            answer(&asked, &playing, true, Duration::from_millis(1500))
        });
        assert!(met.ok);
        assert_eq!(met.text, "audio playing: yes, after 1.5 s.");
        assert_eq!((met.data["waited_ms"].as_u64(), met.data["now"]["seconds"].as_f64()), (Some(1500), Some(0.25)));
    }
}
