//! The local record of songs shown from playlist items and its CCLI export.

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use sp_model::Uuid;

use crate::{App, control::Reply, home::HomeState, i18n::t};

#[derive(Debug, Deserialize, Serialize)]
struct Use {
    shown_at: String,
    item: Uuid,
    song: String,
    title: String,
    ccli: String,
    authors: String,
    copyright: String,
    playlist: String,
}

impl Use {
    fn time(&self) -> Option<ZonedDateTime> {
        crate::when::read_rfc3339(&self.shown_at)
    }
}

/// How long a song's use is kept, in months.
const KEPT_FOR: i32 = 24;

#[derive(Default)]
pub struct History {
    path: Option<PathBuf>,
    uses: Vec<Use>,
    seen: HashSet<(Date, Uuid, String)>,
}

impl History {
    pub fn at_start() -> Self {
        let Some(path) = crate::bible_store::data_dir().map(|dir| dir.join("song-uses.jsonl")) else {
            return Self::default();
        };
        Self::load(path, crate::when::now().date()).unwrap_or_else(|error| {
            crate::applog::problem("song report", &format!("Could not open song uses: {:?}", error.kind()));
            Self::default()
        })
    }

    /// The uses kept, read at the start. A use is kept two years ([`KEPT_FOR`]), counted back from
    /// the newest in the file or today, whichever is earlier: never from the computer's clock alone,
    /// which may be set years wrong as it starts. Nor are uses dropped across a gap of more than two
    /// years between them, which is a clock that jumped rather than two years of services. A line
    /// that can't be read is kept as it is, and left out of reports.
    fn load(path: PathBuf, today: Date) -> io::Result<Self> {
        let mut history = Self { path: Some(path.clone()), ..Self::default() };
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(history),
            Err(error) => return Err(error),
        };
        // Each line, with its use when it can be read. The piece after the last newline is a line
        // too when it holds something: a write cut short.
        type Line<'a> = (&'a [u8], Option<(Date, Use)>);
        let lines: Vec<Line> = bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.trim_ascii().is_empty())
            .map(|line| {
                let read = serde_json::from_slice::<Use>(line).ok();
                (line, read.and_then(|row| Some((row.time()?.date(), row))))
            })
            .collect();
        let days = || lines.iter().filter_map(|(_, read)| read.as_ref().map(|(day, _)| *day));
        let newest = days().max().map_or(today, |newest| newest.min(today));
        let mut cutoff = crate::when::months_before(newest, KEPT_FOR).unwrap_or(Date::MIN);
        let (gone, still) = (days().filter(|day| *day < cutoff).max(), days().filter(|day| *day >= cutoff).min());
        if let (Some(gone), Some(still)) = (gone, still)
            && crate::when::months_before(still, KEPT_FOR).is_some_and(|two_years_before| gone < two_years_before)
        {
            cutoff = Date::MIN;
        }
        let mut kept = Vec::new();
        for (line, read) in lines {
            if let Some((day, row)) = read {
                if day < cutoff {
                    continue;
                }
                history.seen.insert((day, row.item, row.song.clone()));
                history.uses.push(row);
            }
            kept.extend_from_slice(line);
            kept.push(b'\n');
        }
        if kept != bytes {
            crate::whole_file::replace(&path, &path.with_extension("jsonl.tmp"), &kept)?;
        }
        Ok(history)
    }

    fn record(&mut self, row: Use, day: Date) -> io::Result<()> {
        let key = (day, row.item, row.song.clone());
        if self.seen.contains(&key) {
            return Ok(());
        }
        let path = self.path.as_ref().ok_or(io::ErrorKind::NotFound)?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut line = serde_json::to_vec(&row)?;
        line.push(b'\n');
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        let before = file.metadata()?.len();
        if let Err(error) = file.write_all(&line) {
            file.set_len(before)?;
            return Err(error);
        }
        self.seen.insert(key);
        self.uses.push(row);
        Ok(())
    }

    fn report(&self, range: Range) -> Vec<Row<'_>> {
        let mut songs = HashMap::new();
        for used in &self.uses {
            let Some(time) = used.time() else { continue };
            if range.includes(time.date()) {
                // Keep the most recent details in the range, including any CCLI number added since
                // this song's first use.
                add_total(&mut songs, &used.song, time, Row::from(used));
            }
        }
        let mut numbered = HashMap::new();
        let mut rows = Vec::new();
        for (time, row) in songs.into_values() {
            if row.ccli.is_empty() {
                rows.push(row);
            } else {
                // Different arrangements kept as separate songs can share a CCLI number.
                add_total(&mut numbered, row.ccli, time, row);
            }
        }
        rows.extend(numbered.into_values().map(|(_, row)| row));
        rows.sort_by(|a, b| {
            let without_number = a.ccli.is_empty().cmp(&b.ccli.is_empty());
            without_number
                .then_with(|| crate::catalog::compare_titles(a.title, b.title))
                .then_with(|| (a.title, a.ccli, a.authors, a.count).cmp(&(b.title, b.ccli, b.authors, b.count)))
        });
        rows
    }
}

/// The source of the slide on screen, captured when it goes live. Opening a different playlist
/// while the slide stays on screen must not change its source.
pub struct Source {
    pub presentation: usize,
    item: Uuid,
    song: String,
    playlist: String,
    pub pending: bool,
}

impl Source {
    pub fn new(show: &sp_engine::Show, state: &HomeState, presentation: usize, item: usize) -> Option<Self> {
        let (playlist, key) = state.song_at_playlist_item(show, presentation, item)?;
        Some(Self {
            presentation,
            item: *playlist.uids().get(item)?,
            song: key.to_owned(),
            playlist: playlist.name.clone(),
            pending: true,
        })
    }
}

#[derive(Clone, Copy, Default)]
pub struct Range {
    from: Option<Date>,
    to: Option<Date>,
}

impl Range {
    pub fn new(from: Option<Date>, to: Option<Date>) -> Option<Self> {
        (!matches!((from, to), (Some(from), Some(to)) if from > to)).then_some(Self { from, to })
    }

    fn includes(self, date: Date) -> bool {
        self.from.is_none_or(|from| date >= from) && self.to.is_none_or(|to| date <= to)
    }
}

pub fn date(typed: &str) -> Option<Date> {
    let date = Date::strptime("%Y-%m-%d", typed).ok()?;
    (typed.len() == 10 && date.strftime("%Y-%m-%d").to_string() == typed).then_some(date)
}

struct Options {
    range: Range,
    csv: bool,
}

fn options(args: &[String]) -> Option<Options> {
    let (mut from, mut to, mut csv) = (None, None, false);
    let mut args = args.iter().map(String::as_str);
    while let Some(word) = args.next() {
        match word {
            "--from" if from.is_none() => from = Some(date(args.next()?)?),
            "--to" if to.is_none() => to = Some(date(args.next()?)?),
            "--csv" if !csv => csv = true,
            _ => return None,
        }
    }
    Some(Options { range: Range::new(from, to)?, csv })
}

pub fn valid_options(args: &[String]) -> bool {
    options(args).is_some()
}

#[derive(Serialize)]
struct Row<'a> {
    title: &'a str,
    ccli: &'a str,
    authors: &'a str,
    count: usize,
}

impl<'a> From<&'a Use> for Row<'a> {
    fn from(used: &'a Use) -> Self {
        Self { title: &used.title, ccli: &used.ccli, authors: &used.authors, count: 1 }
    }
}

impl Row<'_> {
    fn number(&self) -> &str {
        if self.ccli.is_empty() { "no CCLI number" } else { self.ccli }
    }
}

fn add_total<'a>(
    totals: &mut HashMap<&'a str, (ZonedDateTime, Row<'a>)>,
    key: &'a str,
    time: ZonedDateTime,
    mut row: Row<'a>,
) {
    use std::collections::hash_map::Entry;
    match totals.entry(key) {
        Entry::Occupied(mut entry) => {
            let (latest, total) = entry.get_mut();
            if time >= *latest {
                row.count += total.count;
                *latest = time;
                *total = row;
            } else {
                total.count += row.count;
            }
        }
        Entry::Vacant(entry) => {
            entry.insert((time, row));
        }
    }
}

fn csv_field(field: &str) -> String {
    // A spreadsheet should open a title or an author's name as text, even if it looks like a formula.
    let formula = field.trim_start().starts_with(['=', '+', '-', '@']) || field.starts_with(['\t', '\r', '\n']);
    let prefix = if formula { "'" } else { "" };
    format!("\"{prefix}{}\"", field.replace('"', "\"\""))
}

fn csv(rows: &[Row<'_>], licence: &str) -> String {
    let licence = licence.trim().replace(['\r', '\n'], " ");
    let mut out = format!("# CCLI licence number: {licence}\r\nTitle,CCLI Song #,Authors,Count");
    for row in rows {
        out.push_str(&format!(
            "\r\n{},{},{},{}",
            csv_field(row.title),
            csv_field(row.number()),
            csv_field(row.authors),
            row.count
        ));
    }
    out
}

fn unavailable() -> &'static str {
    t("song_report.unavailable", "Could not open the song use history.")
}

impl App {
    pub fn count_song_report_use(&mut self) {
        let Some(source) = self.live_song_report.as_mut().filter(|source| source.pending) else { return };
        let Some(running) = self.running.as_mut() else { return };
        let screen_windows = &running.screen_windows;
        let state = &mut running.home_state;
        if state.output_stopped
            || state.test_picture().is_some()
            || state.identify
            || running.overlay_sent.as_ref().is_some_and(|overlay| overlay.test_pattern.is_some())
            || running.identify_sent.is_some()
            || !self.frame_sent.as_ref().is_some_and(|frame| frame.enabled && !frame.words_hidden)
            || !state.screens.iter().zip(&state.screen_status).any(|(screen, (_, active))| {
                *active
                    && !screen.is_off()
                    && screen.kind == crate::screens::Kind::Audience
                    && screen.look.slides
                    && screen.look.key_of.is_none()
                    && match &screen.output {
                        crate::screens::Output::Automatic
                        | crate::screens::Output::Display(_)
                        | crate::screens::Output::Window => {
                            screen_windows.iter().any(|window| window.screen == screen.id && !window.hidden)
                        }
                        _ => true,
                    }
            })
        {
            return;
        }
        let Some((song, slide)) = self.show.live_slide() else { return };
        if !self.frame_sent.as_ref().and_then(|frame| frame.slide.as_ref()).is_some_and(|sent| sent.id == slide.id) {
            return;
        }
        source.pending = false;
        if !song.slides().any(|(_, slide)| slide.has_song_words()) {
            return;
        }
        let now = crate::when::now();
        let row = Use {
            shown_at: crate::when::rfc3339_seconds(&now),
            item: source.item,
            song: source.song.clone(),
            title: song.title.clone(),
            ccli: song.copyright.ccli_song.trim().to_owned(),
            authors: song.copyright.author.clone(),
            copyright: song.copyright.line(&song.title, state.ccli_licence.trim()),
            playlist: source.playlist.clone(),
        };
        if let Err(error) = self.song_history.record(row, now.date()) {
            crate::applog::problem("song report", &format!("Could not record a song use: {:?}", error.kind()));
            state.notices.trouble(t("song_report.record_failed", "Could not record the song use."));
        }
    }

    pub fn ctl_song_report(&self, args: &[String]) -> Result<Reply, String> {
        let Options { range, csv: as_csv } =
            options(args).ok_or("songs report [--from YYYY-MM-DD] [--to YYYY-MM-DD] [--csv]")?;
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        if self.song_history.path.is_none() {
            return Err(unavailable().to_owned());
        }
        let licence = state.ccli_licence.trim();
        let rows = self.song_history.report(range);
        let text = if as_csv {
            csv(&rows, licence)
        } else if rows.is_empty() {
            "No song uses in this range.".to_owned()
        } else {
            rows.iter()
                .map(|row| format!("{}: {} ({})", row.title.replace(['\r', '\n'], " "), row.count, row.number()))
                .collect::<Vec<_>>()
                .join("\n")
        };
        Ok(Reply::with(text, serde_json::json!({"ccli_licence": licence, "songs": rows})))
    }

    pub fn save_song_report(&mut self, range: Range) {
        let Some(running) = self.running.as_mut() else { return };
        if self.song_history.path.is_none() {
            running.home_state.notices.trouble(unavailable());
            return;
        }
        let rows = self.song_history.report(range);
        let mut text = csv(&rows, &running.home_state.ccli_licence);
        text.push_str("\r\n");
        use crate::dialogs::{Choose, Files, For, Window};
        let files = Files::new(Choose::Save, t("song_report.save", "Save Song Report"))
            .file_name("song-report.csv".to_owned())
            .filter("CSV", &["csv"]);
        self.ask(For::SongReport { text }, Window::Files(files));
    }

    pub fn write_song_report(&mut self, to: &Path, text: &str) {
        let temporary = to.with_extension(format!("{}.tmp", Uuid::new_v4()));
        let said = crate::whole_file::replace(to, &temporary, text.as_bytes()).map_or_else(
            |error| {
                Err(crate::i18n::tf(
                    "song_report.save_failed",
                    "Could not save the song report: {error}",
                    &[("error", &crate::notices::write_problem(&error))],
                ))
            },
            |()| Ok(t("song_report.saved", "Song report saved.").to_owned()),
        );
        if let Some(running) = self.running.as_mut() {
            running.home_state.notices.outcome(said);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::whole_file::tests::TestDir;

    fn row(day: &str, item: u128, song: &str, title: &str, ccli: &str) -> Use {
        Use {
            shown_at: format!("{day}T10:30:00-06:00"),
            item: Uuid::from_u128(item),
            song: song.to_owned(),
            title: title.to_owned(),
            ccli: ccli.to_owned(),
            authors: "A. Writer, B. Writer".to_owned(),
            copyright: "© 2020 Publisher".to_owned(),
            playlist: "Sunday".to_owned(),
        }
    }

    #[test]
    fn song_report_csv_includes_only_the_range_and_puts_unnumbered_songs_last() {
        let history = History {
            uses: vec![
                row("2026-10-31", 1, "river", "The \"River\"", "4321"),
                row("2026-11-01", 1, "river", "River", ""),
                row("2026-11-30", 2, "river", "The \"River\"", "4321"),
                row("2026-11-30", 3, "morning", "A Morning Song", ""),
                row("2026-12-01", 1, "river", "The \"River\"", "4321"),
            ],
            ..History::default()
        };
        let range = Range::new(date("2026-11-01"), date("2026-11-30")).unwrap();
        assert_eq!(
            csv(&history.report(range), "12345"),
            concat!(
                "# CCLI licence number: 12345\r\n",
                "Title,CCLI Song #,Authors,Count\r\n",
                "\"The \"\"River\"\"\",\"4321\",\"A. Writer, B. Writer\",2\r\n",
                "\"A Morning Song\",\"no CCLI number\",\"A. Writer, B. Writer\",1"
            )
        );
    }

    /// A file of song uses written before (with chrono): read as it is, left as it is, and each
    /// use counted on the day where it was shown, whatever the offset.
    #[test]
    fn a_song_use_file_from_before_reads_the_same() {
        let dir = TestDir::new("song-uses-before");
        let path = dir.0.join("song-uses.jsonl");
        // As the app writes each line (`record`), with the time as chrono wrote it.
        let line = |shown_at: &str, item: u128| {
            let used = Use { shown_at: shown_at.to_owned(), ..row("2026-11-29", item, "river", "River", "4321") };
            serde_json::to_string(&used).unwrap() + "\n"
        };
        let before = [
            line("2026-11-29T10:31:07-06:00", 1),
            line("2026-11-29T23:59:59-06:00", 2),
            line("2026-11-30T00:15:00+01:00", 3),
        ]
        .concat();
        fs::write(&path, &before).unwrap();
        let history = History::load(path.clone(), date("2026-12-08").unwrap()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), before, "left as it was");
        assert_eq!(history.uses.len(), 3);
        let count = |from: &str, to: &str| {
            let range = Range::new(date(from), date(to)).unwrap();
            history.report(range).first().map_or(0, |row| row.count)
        };
        assert_eq!(count("2026-11-29", "2026-11-29"), 2, "late on the 29th in Chicago is still the 29th");
        assert_eq!(count("2026-11-30", "2026-11-30"), 1, "just after midnight in Berlin is the 30th");
    }

    #[test]
    fn song_use_history_prunes_at_start_and_remembers_the_day_after_restart() {
        let dir = TestDir::new("song-uses");
        let path = dir.0.join("song-uses.jsonl");
        let today = date("2026-12-08").unwrap();
        let mut history = History::load(path.clone(), today).unwrap();
        for day in ["2024-12-07", "2024-12-08", "2026-12-08"] {
            history.record(row(day, 1, "river", "River", "4321"), date(day).unwrap()).unwrap();
        }
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 3);
        let mut history = History::load(path.clone(), today).unwrap();
        history.record(row("2026-12-08", 1, "river", "River", "4321"), today).unwrap();
        history.record(row("2026-12-08", 2, "river", "River", "4321"), today).unwrap();
        let kept = fs::read_to_string(path).unwrap();
        assert!(!kept.contains("2024-12-07"), "{kept}");
        assert!(kept.contains("2024-12-08"), "{kept}");
        assert_eq!(kept.lines().count(), 3, "{kept}");
        assert_eq!(history.report(Range::default())[0].count, 3);
    }

    #[test]
    fn song_use_history_keeps_every_use_with_the_clock_years_wrong_and_lines_it_cant_read() {
        let dir = TestDir::new("song-uses-clock");
        let path = dir.0.join("song-uses.jsonl");
        let mut history = History::load(path.clone(), date("2026-12-08").unwrap()).unwrap();
        for day in ["2025-01-12", "2026-06-07", "2026-12-06"] {
            history.record(row(day, 1, "river", "River", "4321"), date(day).unwrap()).unwrap();
        }
        // A line no version of the app wrote whole, and one cut short at the end.
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"{\"shown_at\": not json}\n{\"shown_at\":\"2026-12-0").unwrap();
        drop(file);
        let written = fs::read_to_string(&path).unwrap();
        // The clock thirty years ahead as the app starts, a song shown then, and again started.
        let ahead = date("2056-12-08").unwrap();
        let mut history = History::load(path.clone(), ahead).unwrap();
        assert_eq!(history.uses.len(), 3);
        history.record(row("2056-12-08", 2, "river", "River", "4321"), ahead).unwrap();
        let history = History::load(path.clone(), ahead).unwrap();
        assert_eq!(history.uses.len(), 4, "every use is kept");
        let kept = fs::read_to_string(&path).unwrap();
        for line in written.lines() {
            assert!(kept.contains(line), "{line:?} is kept: {kept}");
        }
        assert!(kept.contains("\"2026-12-0\n"), "the line cut short ends, so the next use isn't joined to it: {kept}");
        // The clock put right: still nothing lost, and what can't be read isn't in a report.
        let history = History::load(path.clone(), date("2026-12-10").unwrap()).unwrap();
        assert_eq!(history.uses.len(), 4);
        let range = Range::new(date("2025-01-01"), date("2026-12-31")).unwrap();
        assert_eq!(history.report(range)[0].count, 3);
        // A file with nothing wrong in it is left as it is.
        let before = fs::read(&path).unwrap();
        History::load(path.clone(), date("2026-12-10").unwrap()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}
