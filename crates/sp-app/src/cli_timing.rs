//! How long a run of the command line took, step by step, when a tester asks
//! (`SOFTPRESENTER_TRACE_CLI`): from the program's start, as Windows noted it, to `main`, then to
//! the console set up, connected to the app, the request sent, the reply read and the reply
//! printed. Said in one line as the run ends, so a command that is slow on someone's computer
//! shows where its time went. What the program does after that line (ending, which the system
//! does) and what started it (a shell, a script) are not in it: the time a script measures less
//! the line's whole is theirs. The app's own share, from the request read to the reply written,
//! is in the app's log (`control::answer`), with the same switch set for the app.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// Where the line goes: the standard error (`=1`), or added to the end of a file (any other
/// value: its path), for a script whose shell turns the standard error into something else
/// (Windows PowerShell 5.1's `2>&1` makes each line an error record).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Stderr,
    File(PathBuf),
}

/// What the switch asks for, read once; `None` when it isn't set (or is `0`).
pub fn asked() -> Option<&'static Said> {
    static ASKED: OnceLock<Option<Said>> = OnceLock::new();
    // Testing aid: SOFTPRESENTER_TRACE_CLI=1 (or a file's path) says, as each run of the command
    // line ends, how long each of its steps took; the app logs its share of each command.
    ASKED.get_or_init(|| said_by(crate::testing_aids::any_copy_var("SOFTPRESENTER_TRACE_CLI").as_deref())).as_ref()
}

/// What a value of the switch asks for.
fn said_by(value: Option<&str>) -> Option<Said> {
    match value?.trim() {
        "" | "0" => None,
        "1" => Some(Said::Stderr),
        path => Some(Said::File(PathBuf::from(path))),
    }
}

/// One run: when `main` began, how long before that the program began and the processor time it
/// had used by then (where the system says: Windows), and the steps since.
struct Run {
    main: Instant,
    before: Option<(Duration, Duration)>,
    steps: Vec<(&'static str, Instant)>,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);

/// The most steps kept: a long-running use of the client (`sp mcp`, or `job` asked again and
/// again) never grows the list without end.
const MOST_STEPS: usize = 64;

/// Notes that `main` has begun: the first thing it does. Nothing unless the switch is set.
pub fn main_began() {
    if asked().is_none() {
        return;
    }
    let main = Instant::now();
    // Windows notes the start by its clock's last tick, so it is never after now; a clock set back
    // in between counts as no time.
    let before = sp_winapi::process_start()
        .map(|start| (SystemTime::now().duration_since(start.made).unwrap_or_default(), start.processor));
    if let Ok(mut run) = RUN.lock() {
        *run = Some(Run { main, before, steps: Vec::new() });
    }
}

/// Notes that a step has just ended.
pub fn mark(step: &'static str) {
    if asked().is_none() {
        return;
    }
    let at = Instant::now();
    if let Ok(mut run) = RUN.lock()
        && let Some(run) = run.as_mut()
        && run.steps.len() < MOST_STEPS
    {
        run.steps.push((step, at));
    }
}

/// Says the line, as a run of the command line ends.
pub fn finish() {
    let Some(said) = asked() else { return };
    let end = Instant::now();
    let Some(run) = RUN.lock().ok().and_then(|mut run| run.take()) else { return };
    let processor = sp_winapi::process_start().map(|start| start.processor);
    let line = words(run.before, run.main, &run.steps, end, processor);
    match said {
        Said::Stderr => {
            let _ = writeln!(std::io::stderr(), "{line}");
        }
        Said::File(path) => {
            let file = std::fs::OpenOptions::new().create(true).append(true).open(path);
            if let Ok(mut file) = file {
                let _ = writeln!(file, "{line}");
            }
        }
    }
}

/// Milliseconds, to a tenth (counted from whole microseconds, so a test's figures come out as
/// written).
fn ms(time: Duration) -> String {
    format!("{:.1} ms", time.as_micros() as f64 / 1000.0)
}

/// The line: how long before `main` the program began (when known), each step with the time
/// since the one before (the first, since `main`), and the whole.
fn words(
    before: Option<(Duration, Duration)>,
    main: Instant,
    steps: &[(&'static str, Instant)],
    end: Instant,
    processor: Option<Duration>,
) -> String {
    let mut said = String::from("sp timing: ");
    match before {
        Some((before, used)) => said.push_str(&format!(
            "{} from the program's start to main ({} of processor time by then); then ",
            ms(before),
            ms(used)
        )),
        None => said.push_str("when the program started isn't known on this system; from main: "),
    }
    let mut last = main;
    let each: Vec<String> = steps
        .iter()
        .map(|(step, at)| {
            let took = at.saturating_duration_since(last);
            last = last.max(*at);
            format!("{step} {}", ms(took))
        })
        .collect();
    said.push_str(&if each.is_empty() { "nothing noted".to_owned() } else { each.join(", ") });
    let from_main = end.saturating_duration_since(main);
    match before {
        Some((before, _)) => {
            said.push_str(&format!("; {} from the program's start to the end", ms(before + from_main)))
        }
        None => said.push_str(&format!("; {} from main to the end", ms(from_main))),
    }
    if let Some(used) = processor {
        said.push_str(&format!(", {} of processor time in all", ms(used)));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_says_where_the_line_goes() {
        assert_eq!(said_by(None), None);
        assert_eq!(said_by(Some("")), None);
        assert_eq!(said_by(Some("0")), None);
        assert_eq!(said_by(Some("1")), Some(Said::Stderr));
        assert_eq!(said_by(Some(" 1\n")), Some(Said::Stderr), "a value with spaces around it");
        assert_eq!(
            said_by(Some(r"C:\Users\offic\softpresenter-test\cli-timing.txt")),
            Some(Said::File(PathBuf::from(r"C:\Users\offic\softpresenter-test\cli-timing.txt")))
        );
    }

    #[test]
    fn each_step_is_said_with_the_time_since_the_one_before_and_the_start_before_main() {
        let main = Instant::now();
        let at = |micros: u64| main + Duration::from_micros(micros);
        let steps = [
            ("console set up", at(100)),
            ("connected", at(2_000)),
            ("request sent", at(2_100)),
            ("reply read", at(7_300)),
            ("reply printed", at(7_600)),
        ];
        let before = Some((Duration::from_micros(38_300), Duration::from_millis(11)));
        assert_eq!(
            words(before, main, &steps, at(7_700), Some(Duration::from_millis(19))),
            "sp timing: 38.3 ms from the program's start to main (11.0 ms of processor time by then); then \
             console set up 0.1 ms, connected 1.9 ms, request sent 0.1 ms, reply read 5.2 ms, reply printed 0.3 ms; \
             46.0 ms from the program's start to the end, 19.0 ms of processor time in all"
        );
    }

    #[test]
    fn without_the_systems_word_on_the_start_the_line_counts_from_main() {
        let main = Instant::now();
        let at = |micros: u64| main + Duration::from_micros(micros);
        // `help`, which reaches no app: no connection, no request.
        let steps = [("console set up", at(60)), ("reply printed", at(450))];
        assert_eq!(
            words(None, main, &steps, at(500), None),
            "sp timing: when the program started isn't known on this system; from main: console set up 0.1 ms, \
             reply printed 0.4 ms; 0.5 ms from main to the end"
        );
        assert_eq!(
            words(None, main, &[], at(1_000), None),
            "sp timing: when the program started isn't known on this system; from main: nothing noted; \
             1.0 ms from main to the end"
        );
    }

    #[test]
    fn a_step_noted_out_of_turn_never_takes_time_away() {
        let main = Instant::now();
        let at = |micros: u64| main + Duration::from_micros(micros);
        let steps = [("a", at(2_000)), ("b", at(1_000)), ("c", at(3_000))];
        let said = words(None, main, &steps, at(3_000), None);
        assert!(said.contains("a 2.0 ms, b 0.0 ms, c 1.0 ms"), "{said}");
    }
}
