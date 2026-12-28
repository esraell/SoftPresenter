//! A chart's numbers: written the way the file's format code says, and the steps of an axis.

/// The longest format code read; a longer one is no real one.
const LONGEST_CODE: usize = 255;
/// The most steps an axis has, whatever the file asks for.
pub const MOST_STEPS: usize = 60;

/// What a format code needs to know about its file.
#[derive(Clone, Copy, Default)]
pub struct Calendar {
    /// Days are counted from 1904, as older Macs did.
    pub from_1904: bool,
    /// The names of the months may be written in English; else a date is written in numbers.
    pub english: bool,
}

/// A number with nothing said about its form: as many decimals as it has, ten digits at most.
pub fn plain(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return "0".to_owned();
    }
    let digits = value.abs().log10().floor() as i32;
    if !(-9..15).contains(&digits) {
        return format!("{value:.3E}");
    }
    trimmed(format!("{value:.*}", (9 - digits).clamp(0, 12) as usize), 0)
}

/// Without the zeros at the end, but for `least` decimals.
fn trimmed(mut number: String, least: usize) -> String {
    if let Some(point) = number.find('.') {
        while number.len() > point + 1 + least && number.ends_with('0') {
            number.pop();
        }
        if number.ends_with('.') {
            number.pop();
        }
    }
    if number.trim_start_matches('-').chars().all(|c| matches!(c, '0' | '.')) {
        number = number.trim_start_matches('-').to_owned();
    }
    number
}

/// The parts of a format code, for numbers above zero, below it and zero.
fn sections(code: &str) -> Vec<Vec<char>> {
    let mut found = vec![Vec::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in code.chars() {
        if c == ';' && !quoted && !escaped {
            found.push(Vec::new());
            continue;
        }
        if c == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = c == '\\' && !escaped && !quoted;
        found.last_mut().expect("starts with one").push(c);
    }
    found
}

/// A piece of a format code.
#[derive(Debug, PartialEq)]
enum Piece {
    Words(String),
    /// The digits' pattern (`#,##0.00`).
    Digits(String),
    /// A percent sign that counts in hundredths, not one that is only written.
    Percent,
    /// A letter of a date, and how many of it.
    Date(char, usize),
    /// AM or PM.
    Half,
    General,
}

/// `None` for a code with something in it that isn't read here.
fn pieces(section: &[char]) -> Option<Vec<Piece>> {
    let mut found: Vec<Piece> = Vec::new();
    let say = |found: &mut Vec<Piece>, c: char| match found.last_mut() {
        Some(Piece::Words(words)) => words.push(c),
        _ => found.push(Piece::Words(c.to_string())),
    };
    let starts = |at: usize, words: &str| {
        words.chars().enumerate().all(|(n, c)| section.get(at + n).is_some_and(|s| s.eq_ignore_ascii_case(&c)))
    };
    let mut at = 0;
    while let Some(&c) = section.get(at) {
        at += 1;
        match c {
            '"' => {
                while let Some(&c) = section.get(at) {
                    at += 1;
                    if c == '"' {
                        break;
                    }
                    say(&mut found, c);
                }
            }
            '\\' => {
                section.get(at).into_iter().for_each(|c| say(&mut found, *c));
                at += 1;
            }
            // Room as wide as a letter, or filled up with one.
            '_' | '*' => at += 1,
            '[' => {
                let inside: String = section[at..].iter().take_while(|c| **c != ']').collect();
                at += inside.chars().count() + 1;
                if inside.starts_with(['h', 'm', 's', 'H', 'M', 'S']) {
                    return None;
                }
                if let Some(money) = inside.strip_prefix('$') {
                    money.chars().take_while(|c| *c != '-').for_each(|c| say(&mut found, c));
                }
            }
            '0' | '#' | '?' | '.' | ',' => match found.last_mut() {
                Some(Piece::Digits(pattern)) => pattern.push(c),
                _ => found.push(Piece::Digits(c.to_string())),
            },
            'G' | 'g' if starts(at - 1, "General") => {
                at += 6;
                found.push(Piece::General);
            }
            'A' | 'a' if starts(at - 1, "AM/PM") => {
                at += 4;
                found.push(Piece::Half);
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                let c = c.to_ascii_lowercase();
                match found.last_mut() {
                    Some(Piece::Date(same, count)) if *same == c => *count += 1,
                    _ => found.push(Piece::Date(c, 1)),
                }
            }
            '%' => found.push(Piece::Percent),
            '@' => return None,
            c if c.is_ascii_alphabetic() => return None,
            c => say(&mut found, c),
        }
    }
    Some(found)
}

/// Which numbers a section is for, where it says (`[>=1000]`): what it compares with, and how.
type Condition = (String, f64);

/// A section's condition, taken out of it. An error for one that is no condition.
fn condition(section: &mut Vec<char>) -> Result<Option<Condition>, ()> {
    let (mut quoted, mut at) = (false, 0);
    while let Some(&c) = section.get(at) {
        match c {
            '"' => quoted = !quoted,
            '\\' if !quoted => at += 1,
            '[' if !quoted => {
                let inside: String = section[at + 1..].iter().take_while(|c| **c != ']').collect();
                let end = (at + 2 + inside.chars().count()).min(section.len());
                if inside.starts_with(['=', '<', '>']) {
                    let number = inside.trim_start_matches(['=', '<', '>']);
                    let how = inside[..inside.len() - number.len()].to_owned();
                    let known = matches!(how.as_str(), "=" | "<" | ">" | "<=" | ">=" | "<>");
                    let number = number.trim().parse::<f64>().ok().filter(|v| known && v.is_finite()).ok_or(())?;
                    section.drain(at..end);
                    return Ok(Some((how, number)));
                }
                at = end;
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    Ok(None)
}

/// The section for a number, and whether that leaves it to us to write a minus.
fn section_for(value: f64, code: &str) -> Option<(Vec<char>, bool)> {
    let mut sections = sections(code);
    // (A fourth is for words.)
    sections.truncate(3);
    let conditions = sections.iter_mut().map(condition).collect::<Result<Vec<_>, ()>>().ok()?;
    let (at, sign) = if conditions.iter().any(Option::is_some) {
        let last = sections.len() - 1;
        let is_for = |at: usize| match &conditions[at] {
            Some((how, than)) => match how.as_str() {
                "=" => value == *than,
                "<>" => value != *than,
                "<" => value < *than,
                "<=" => value <= *than,
                ">" => value > *than,
                _ => value >= *than,
            },
            None if at == last => true,
            None if at == 0 => value > 0.0,
            None => value < 0.0,
        };
        let at = (0..=last).find(|at| is_for(*at))?;
        // One that is for all numbers below zero says so itself.
        let only_below = match &conditions[at] {
            Some((how, than)) => how == "<" && *than == 0.0,
            None => at != last,
        };
        (at, value < 0.0 && !only_below)
    } else {
        match sections.len() {
            0 | 1 => (0, value < 0.0),
            2 => (usize::from(value < 0.0), false),
            _ if value < 0.0 => (1, false),
            _ if value == 0.0 => (2, false),
            _ => (0, false),
        }
    };
    Some((sections.swap_remove(at), sign))
}

/// Whether a format code writes numbers in hundredths.
pub fn in_percent(code: &str) -> bool {
    let section = if code.len() > LONGEST_CODE { None } else { section_for(1.0, code) };
    section.and_then(|(section, _)| pieces(&section)).is_some_and(|pieces| pieces.contains(&Piece::Percent))
}

/// A number as its format code writes it, which may be nothing at all; one it doesn't know comes as
/// a plain number.
pub fn shown(value: f64, code: &str, calendar: Calendar) -> String {
    if !value.is_finite() {
        return String::new();
    }
    if code.len() > LONGEST_CODE || code.trim().is_empty() {
        return plain(value);
    }
    let Some((section, sign)) = section_for(value, code) else { return plain(value) };
    let Some(pieces) = pieces(&section) else { return plain(value) };
    let dated = pieces.iter().any(|piece| matches!(piece, Piece::Date(..)));
    // (In a date a point or a comma is itself.)
    let written = if dated { date(value, &pieces, calendar) } else { number(value.abs(), &pieces) };
    let Some(words) = written else { return plain(value) };
    let words = words.trim();
    // What rounds to nothing isn't below it.
    let below = sign && !dated && !words.starts_with(['-', '(']) && words.chars().any(|c| matches!(c, '1'..='9'));
    if below { format!("-{words}") } else { words.to_owned() }
}

fn number(value: f64, pieces: &[Piece]) -> Option<String> {
    if pieces.iter().filter(|piece| matches!(piece, Piece::Digits(_) | Piece::General)).count() > 1 {
        return None;
    }
    let hundredths = pieces.iter().filter(|piece| **piece == Piece::Percent).count();
    let mut value = value * 100_f64.powi(hundredths.min(3) as i32);
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Words(words) => out.push_str(words),
            Piece::Percent => out.push('%'),
            Piece::General => out.push_str(&plain(value)),
            Piece::Digits(pattern) => {
                // Commas at the end show thousands, or millions.
                let kept = pattern.trim_end_matches(',');
                value /= 1000_f64.powi((pattern.len() - kept.len()).min(5) as i32);
                let (whole, part) = kept.split_once('.').unwrap_or((kept, ""));
                if part.contains(['.', ',']) {
                    return None;
                }
                let grouped = whole.contains(',');
                let least = whole.matches('0').count();
                let most = part.len().min(12);
                // (A half goes up, where the writing of a number would take the even one.)
                let near = (value * 10_f64.powi(most as i32)).round() / 10_f64.powi(most as i32);
                let near = if near.is_finite() { near } else { value };
                let rounded = trimmed(format!("{near:.most$}"), part.matches('0').count().min(most));
                let (digits, rest) = rounded.split_once('.').map_or((rounded.as_str(), None), |(d, r)| (d, Some(r)));
                let digits = if least == 0 && digits == "0" { "" } else { digits };
                let digits = format!("{digits:0>least$}");
                for (n, digit) in digits.chars().enumerate() {
                    if grouped && n > 0 && (digits.len() - n).is_multiple_of(3) {
                        out.push(',');
                    }
                    out.push(digit);
                }
                if let Some(rest) = rest {
                    out.push('.');
                    out.push_str(rest);
                }
            }
            Piece::Date(..) | Piece::Half => return None,
        }
    }
    Some(out)
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = ["Saturday", "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday"];

/// The year, month and day of a day counted from 1 January 1970.
fn civil(days: i64) -> (i64, usize, i64) {
    // Years from March, so that a leap day is a year's last, in ages of 400 years.
    let days = days + 719_468;
    let (age, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + age * 400 + i64::from(month <= 2), month as usize, date)
}

/// The day a year, month and day are, counted from 1 January 1970.
fn day_of(year: i64, month: usize, day: i64) -> i64 {
    let month = month as i64;
    let year = if month <= 2 { year - 1 } else { year };
    let (age, year) = (year.div_euclid(400), year.rem_euclid(400));
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    age * 146_097 + year * 365 + year / 4 - year / 100 + of_year - 719_468
}

/// What an axis of dates counts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    Days,
    Months,
    Years,
}

impl Calendar {
    fn days_to_1970(self) -> i64 {
        if self.from_1904 { 1_462 - 25_569 } else { -25_569 }
    }

    /// The day, month or year a file's date is in, counted from some first one. `None` for a number
    /// that is no date.
    pub fn place(self, date: f64, unit: Unit) -> Option<i64> {
        let last = if self.from_1904 { 2_957_003.0 } else { 2_958_465.0 };
        if !(0.0..=last).contains(&date.floor()) {
            return None;
        }
        let days = date.floor() as i64;
        let (year, month, _) = civil(days + self.days_to_1970());
        Some(match unit {
            Unit::Days => days,
            Unit::Months => year * 12 + month as i64 - 1,
            Unit::Years => year,
        })
    }

    /// The first day of such a place, as the file writes dates.
    pub fn starts(self, place: i64, unit: Unit) -> f64 {
        let days = match unit {
            Unit::Days => return place as f64,
            Unit::Months => day_of(place.div_euclid(12), place.rem_euclid(12) as usize + 1, 1),
            Unit::Years => day_of(place, 1, 1),
        };
        (days - self.days_to_1970()) as f64
    }

    /// The same day so many months later, or the last of that month when it has no such day.
    pub fn months_later(self, date: f64, months: i64) -> f64 {
        let (year, month, day) = civil(date.floor() as i64 + self.days_to_1970());
        let to = year * 12 + month as i64 - 1 + months;
        let first = |place: i64| day_of(place.div_euclid(12), place.rem_euclid(12) as usize + 1, 1);
        ((first(to) + day - 1).min(first(to + 1) - 1) - self.days_to_1970()) as f64
    }
}

fn date(value: f64, pieces: &[Piece], calendar: Calendar) -> Option<String> {
    let value = value + if calendar.from_1904 { 1_462.0 } else { 0.0 };
    if !(0.0..2_958_466.0).contains(&value) {
        return None;
    }
    let days = value.floor() as i64;
    let seconds = ((value - value.floor()) * 86_400.0).round() as i64;
    let (year, month, day) = civil(days - 25_569);
    let name = |names: &str, long: bool| if long { names.to_owned() } else { names[..3].to_owned() };
    let named = |p: &Piece| matches!(p, Piece::Date('m' | 'd', 3..));
    if !calendar.english && pieces.iter().any(named) {
        let has = |wanted: char| pieces.iter().any(|p| matches!(p, Piece::Date(c, _) if *c == wanted));
        return Some(match (has('d'), has('y')) {
            (true, true) => format!("{day:02}.{month:02}.{year}"),
            (true, false) => format!("{day:02}.{month:02}"),
            _ => format!("{month:02}.{year}"),
        });
    }
    let half = pieces.contains(&Piece::Half);
    let hour = seconds / 3600 % 24;
    let mut out = String::new();
    // An `m` beside hours or seconds is minutes.
    let mut last = ' ';
    for (at, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Words(words) => out.push_str(words),
            Piece::Digits(pattern) if pattern.chars().all(|c| matches!(c, '.' | ',')) => out.push_str(pattern),
            Piece::Half => out.push_str(if hour < 12 { "AM" } else { "PM" }),
            Piece::Date(letter, count) => {
                let next =
                    pieces[at + 1..].iter().find_map(|p| if let Piece::Date(c, _) = p { Some(*c) } else { None });
                out.push_str(&match (letter, count) {
                    ('y', 1..=2) => format!("{:02}", year.rem_euclid(100)),
                    ('y', _) => year.to_string(),
                    ('m', 1) if last == 'h' || next == Some('s') => (seconds / 60 % 60).to_string(),
                    ('m', 2) if last == 'h' || next == Some('s') => format!("{:02}", seconds / 60 % 60),
                    ('m', 1) => month.to_string(),
                    ('m', 2) => format!("{month:02}"),
                    ('m', 5) => MONTHS[month - 1][..1].to_owned(),
                    ('m', n) => name(MONTHS[month - 1], *n > 3),
                    ('d', 1) => day.to_string(),
                    ('d', 2) => format!("{day:02}"),
                    ('d', n) => name(DAYS[days.rem_euclid(7) as usize], *n > 3),
                    ('h', n) => {
                        let hour = if half { (hour + 11) % 12 + 1 } else { hour };
                        if *n > 1 { format!("{hour:02}") } else { hour.to_string() }
                    }
                    (_, 1) => (seconds % 60).to_string(),
                    _ => format!("{:02}", seconds % 60),
                });
                last = *letter;
            }
            Piece::Digits(_) | Piece::General | Piece::Percent => return None,
        }
    }
    Some(out)
}

/// What the file says of an axis: its ends and its step, and the base of one that counts in powers.
#[derive(Clone, Copy, Default, Debug)]
pub struct Asked {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub log: Option<f64>,
}

/// The numbers an axis runs over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// Whether each step is so many times the one before.
    pub log: Option<f64>,
}

impl Scale {
    /// An axis for numbers from `low` to `high`, with at most `most` steps, as far as nothing else
    /// is asked for. `zero`: it has a zero whatever the numbers are, as one that bars stand on.
    pub fn new(low: f64, high: f64, zero: bool, most: usize, asked: Asked) -> Scale {
        let most = most.clamp(2, 10);
        if let Some(base) = asked.log.filter(|base| (2.0..=1000.0).contains(base) && high > 0.0) {
            let power = |v: f64| (v.ln() / base.ln() * 1e9).round() / 1e9;
            let low = if low > 0.0 { low } else { high.min(1.0) };
            // (From one, or from less when there is less: a bar at the axis' start would not be seen.)
            let min = asked.min.filter(|v| *v > 0.0).unwrap_or_else(|| base.powf(power(low).floor().min(0.0)));
            let max = asked.max.filter(|v| *v > min).unwrap_or_else(|| base.powf(power(high).ceil()));
            let max = if max > min { max } else { min * base };
            if max.is_finite() && min > 0.0 {
                // (Powers too many to write are written some at a time.)
                let base = base.powf(((max / min).ln() / base.ln() / 10.0 - 1e-9).ceil().max(1.0));
                return Scale { min, max, step: base, log: Some(base) };
            }
        }
        let (mut low, mut high) = if low <= high { (low, high) } else { (0.0, 1.0) };
        let zero = zero || low == high;
        // A twentieth of the numbers' width stays free beyond the furthest. An axis for numbers
        // that are close together and far from zero starts near them.
        let (free, wide) = ((high - low) / 20.0, high - low);
        let (bottom, top) = (low, high);
        if low < 0.0 {
            low -= free;
        } else {
            low = if zero || wide > high / 6.0 { 0.0 } else { (low - wide / 2.0).max(0.0) };
        }
        if high > 0.0 {
            high += free;
        } else {
            high = if zero || wide > -bottom / 6.0 { 0.0 } else { (top + wide / 2.0).min(0.0) };
        }
        if low == high {
            high = low + 1.0;
        }
        // (Asked for both, an axis may start above all the numbers there are.)
        let end = asked.max.filter(|max| asked.min.is_some_and(|min| min < *max)).unwrap_or(high);
        let low = asked.min.filter(|min| *min < end).unwrap_or(low);
        let high = asked.max.filter(|max| *max > low).unwrap_or(high);
        let fits = |step: f64| {
            let min = if asked.min == Some(low) { low } else { (low / step + 1e-9).floor() * step };
            let max = if asked.max == Some(high) { high } else { min + ((high - min) / step - 1e-9).ceil() * step };
            (min, max, (max - min) / step)
        };
        // (A step far larger than the axis can put its two ends the wrong way round.)
        let whole = Scale { min: low, max: high, step: high - low, log: None };
        let made = |step: f64| {
            let (min, max, _) = fits(step);
            if min < max { Scale { min, max, step, log: None } } else { whole }
        };
        if let Some(step) = asked.step.filter(|step| *step > 0.0 && fits(*step).2 <= MOST_STEPS as f64) {
            return made(step);
        }
        let mut size = 10_f64.powf(((high - low) / most as f64).log10().floor());
        for _ in 0..4 {
            for times in [1.0, 2.0, 5.0] {
                if fits(size * times).2 <= most as f64 + 1e-6 {
                    return made(size * times);
                }
            }
            size *= 10.0;
        }
        whole
    }

    /// For shares of a whole, which run from `low` to `high`: from nothing to all, and below nothing
    /// only when some of them do.
    pub fn shares(low: f64, high: f64, most: usize, asked: Asked) -> Scale {
        let asked = Asked { log: None, ..asked };
        let (low, high) = if low <= high { (low.clamp(-1.0, 0.0), high.clamp(0.0, 1.0)) } else { (0.0, 1.0) };
        let usual = [asked.min, asked.max].iter().flatten().all(|end| (-1.0..=1.0).contains(end));
        let step = asked.step.or_else(|| {
            if !usual {
                return None;
            }
            let step = if most >= 10 {
                0.1
            } else if most >= 5 {
                0.2
            } else {
                0.5
            };
            // From end to end twice as many would be too many.
            Some(if low < 0.0 && high > 0.0 { if step == 0.1 { 0.2 } else { 0.5 } } else { step })
        });
        let made = Scale::new(low, high, true, most, Asked { step, ..asked });
        // Nothing is more than all.
        let min = if asked.min.is_none() { made.min.max(-1.0) } else { made.min };
        let max = if asked.max.is_none() { made.max.min(1.0) } else { made.max };
        // (All of a positive whole is always shown.)
        let max = if asked.max.is_none() && low >= 0.0 && min < 1.0 { 1.0 } else { max };
        if min < max { Scale { min, max, ..made } } else { made }
    }

    /// The numbers written along the axis.
    pub fn steps(&self) -> Vec<f64> {
        let mut found = Vec::new();
        for n in 0..=MOST_STEPS {
            let at = match self.log {
                Some(base) => self.min * base.powi(n as i32),
                None => self.min + self.step * n as f64,
            };
            if at.is_nan() || at > self.max + (self.max - self.min) * 1e-9 {
                break;
            }
            found.push(if at.abs() < self.step.abs() * 1e-9 { 0.0 } else { at });
        }
        found
    }

    /// Where a number is, from 0 at the axis' start to 1 at its end, and beyond them.
    pub fn at(&self, value: f64) -> f64 {
        let share = match self.log {
            Some(_) if value <= 0.0 => 0.0,
            Some(_) => (value / self.min).ln() / (self.max / self.min).ln(),
            None => (value - self.min) / (self.max - self.min),
        };
        if share.is_finite() { share.clamp(-1e6, 1e6) } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: Calendar = Calendar { from_1904: false, english: true };

    #[test]
    fn numbers_are_written_as_their_format_code_says() {
        for (value, code, wanted) in [
            (8.200000000000001, "General", "8.2"),
            (1234.5, "General", "1234.5"),
            (0.0, "General", "0"),
            (1234.5, "0", "1235"),
            (3.12159, "0.0", "3.1"),
            (2.0, "0.00", "2.00"),
            (1_234_567.0, "#,##0", "1,234,567"),
            (-1234.0, "#,##0", "-1,234"),
            (0.256, "0%", "26%"),
            (0.256, "0.0%", "25.6%"),
            (1234.5, "\"$\"#,##0.00", "$1,234.50"),
            (1234.5, "[$€-407]\\ #,##0", "€ 1,235"),
            (1234.4, "$#,##0_);[Red]($#,##0)", "$1,234"),
            (-1234.4, "$#,##0_);[Red]($#,##0)", "($1,234)"),
            (0.0, "_-* #,##0_-;\\-* #,##0_-;_-* \"-\"??_-;_-@_-", "-"),
            (117.55, "_-* #,##0_-;\\-* #,##0_-;_-* \"-\"??_-;_-@_-", "118"),
            (2_500_000.0, "0.0,,\"M\"", "2.5M"),
            (1.5, "#.##", "1.5"),
            (-0.001, "0.0", "0.0"),
            (7.0, "00", "07"),
            // Stranger ones: a plain number.
            (56.25, "[=0]0;[<0.05]\"n.\";0", "56"),
            (0.01, "[=0]0;[<0.05]\"n.\";0", "n."),
            (12.5, "0.00E+00", "12.5"),
            (0.5, "# ?/?", "0.5"),
        ] {
            assert_eq!(shown(value, code, ENGLISH), wanted, "{value} as {code}");
        }
        assert_eq!(shown(f64::NAN, "0", ENGLISH), "");
        assert_eq!(shown(1.0, &"0".repeat(10_000), ENGLISH), "1");
    }

    #[test]
    fn a_percent_sign_that_is_only_written_leaves_the_number_as_it_is() {
        for (value, code, wanted) in
            [(45.0, "0\"%\"", "45%"), (45.0, "0\\%", "45%"), (0.45, "0%", "45%"), (0.45, "0.0 %", "45.0 %")]
        {
            assert_eq!(shown(value, code, ENGLISH), wanted, "{value} as {code}");
        }
        assert!(in_percent("0.0%") && !in_percent("0\"%\"") && !in_percent("0\\%") && !in_percent("0"));
    }

    #[test]
    fn a_minus_is_kept_where_a_section_is_for_other_numbers_too() {
        for (value, code, wanted) in [
            (-500.0, "[>=1000]#,##0,\"K\";0", "-500"),
            (2_000.0, "[>=1000]#,##0,\"K\";0", "2K"),
            (20.0, "[>=1000]#,##0,\"K\";0", "20"),
            (-2_000.0, "[<=-1000]0,\"K\";0", "-2K"),
            (-2_000.0, "[<=-1000]-0;0", "-2000"),
            (-5.0, "[<100]0;0.0", "-5"),
            (-5.0, "[<0](0);0", "(5)"),
            (-5.0, "[>oops]0;0", "-5"),
            (-5.0, "[Red][<100]0.0;0", "-5.0"),
        ] {
            assert_eq!(shown(value, code, ENGLISH), wanted, "{value} as {code}");
        }
    }

    #[test]
    fn a_section_with_nothing_in_it_writes_nothing() {
        for (value, code, wanted) in [
            (5.0, ";;;", ""),
            (-5.0, "0;;0", ""),
            (0.0, "0;-0;", ""),
            (0.0, "0;-0;;@", ""),
            (7.0, "0;-0;", "7"),
            (0.0, "#", ""),
            (0.0, "0;-0;\"none\"", "none"),
            (5.0, "", "5"),
        ] {
            assert_eq!(shown(value, code, ENGLISH), wanted, "{value} as {code}");
        }
    }

    #[test]
    fn dates_have_their_place_among_days_months_and_years() {
        for from_1904 in [false, true] {
            let calendar = Calendar { from_1904, english: true };
            for day in [61.0, 1_000.0, 45_657.0, 45_658.0, 45_716.0, 60_000.0] {
                assert_eq!(calendar.place(day, Unit::Days), Some(day as i64));
                for unit in [Unit::Months, Unit::Years] {
                    let place = calendar.place(day, unit).unwrap();
                    let (start, next) = (calendar.starts(place, unit), calendar.starts(place + 1, unit));
                    assert!(start <= day && day < next, "{day}: {start} {next}");
                }
            }
        }
        let calendar = ENGLISH;
        // From the end of January to the end of February.
        assert_eq!(calendar.months_later(45_688.0, 1), 45_716.0);
        assert_eq!(calendar.months_later(45_658.0, 12), 46_023.0);
        assert_eq!((calendar.place(-1.0, Unit::Days), calendar.place(3e6, Unit::Years)), (None, None));
    }

    #[test]
    fn dates_are_written_in_the_forms_charts_use() {
        for (value, code, wanted) in [
            (45_658.0, "m/d/yyyy", "1/1/2025"),
            (45_716.0, "mmm-yy", "Feb-25"),
            (45_716.0, "d mmmm yyyy", "28 February 2025"),
            (45_658.0, "dddd", "Wednesday"),
            (45_658.75, "h:mm AM/PM", "6:00 PM"),
            (45_658.75, "hh:mm", "18:00"),
            (60.0, "yyyy", "1900"),
            (1e12, "yyyy", "1000000000000"),
        ] {
            assert_eq!(shown(value, code, ENGLISH), wanted, "{value} as {code}");
        }
        assert_eq!(shown(44_196.0, "yyyy", Calendar { from_1904: true, english: true }), "2025");
        assert_eq!(shown(45_716.0, "mmm-yy", Calendar::default()), "02.2025");
    }

    #[test]
    fn an_axis_runs_over_its_numbers_in_five_to_ten_round_steps() {
        let of = |low, high, zero| {
            let scale = Scale::new(low, high, zero, 10, Asked::default());
            (scale.min, scale.max, scale.step)
        };
        assert_eq!(of(1.2, 8.2, true), (0.0, 9.0, 1.0));
        assert_eq!(of(1.8, 5.0, true), (0.0, 6.0, 1.0));
        assert_eq!(of(10.0, 90.0, true), (0.0, 100.0, 10.0));
        assert_eq!(of(731.0, 942.0, true), (0.0, 1000.0, 100.0));
        assert_eq!(of(-30.0, 50.0, true), (-40.0, 60.0, 10.0));
        assert_eq!(of(-50.0, -10.0, true), (-60.0, 0.0, 10.0));
        // Close together and far from zero, for a line.
        let (min, max, _) = of(980.0, 1000.0, false);
        assert!(min > 900.0 && max > 1000.0, "{min} {max}");
        // No width at all, and nothing at all.
        assert_eq!(of(7.0, 7.0, false).0, 0.0);
        assert!(of(0.0, 0.0, true).1 > 0.0);
        assert!(of(f64::INFINITY, f64::NEG_INFINITY, true).1 > 0.0);
    }

    #[test]
    fn an_axis_takes_what_is_asked_unless_it_makes_no_sense() {
        let asked = Asked { min: Some(10.0), max: Some(50.0), step: Some(20.0), log: None };
        let scale = Scale::new(12.0, 80.0, true, 10, asked);
        assert_eq!((scale.min, scale.max, scale.step), (10.0, 50.0, 20.0));
        assert_eq!(scale.steps(), [10.0, 30.0, 50.0]);
        let turned = Asked { min: Some(50.0), max: Some(10.0), step: Some(1e-30), log: None };
        let scale = Scale::new(0.0, 100.0, true, 10, turned);
        assert!(scale.max > scale.min && scale.steps().len() <= 12, "{scale:?}");
        let log = Scale::new(3.0, 4_000.0, true, 10, Asked { log: Some(10.0), ..Asked::default() });
        assert_eq!(log.steps(), [1.0, 10.0, 100.0, 1000.0, 10_000.0]);
        assert!((log.at(100.0) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn shares_run_below_nothing_only_when_some_do() {
        let of = |low, high, most| {
            let scale = Scale::shares(low, high, most, Asked::default());
            (scale.min, scale.max)
        };
        assert_eq!((of(0.0, 1.0, 10), of(0.0, 0.4, 4)), ((0.0, 1.0), (0.0, 1.0)));
        let (min, max) = of(-0.3, 0.7, 10);
        assert!(min <= -0.3 && (-1.0..=-0.3).contains(&min) && (0.7..=1.0).contains(&max), "{min} {max}");
        assert_eq!(of(-1.0, 0.0, 10), (-1.0, 0.0));
        assert_eq!(of(-1.0, 1.0, 3), (-1.0, 1.0));
    }

    #[test]
    fn whatever_is_asked_an_axis_starts_before_it_ends() {
        let ends = [None, Some(-5.0), Some(1.02), Some(0.0), Some(1e12), Some(-1e90), Some(5.0)];
        for min in ends {
            for max in ends {
                for step in [None, Some(1e12), Some(1e-12), Some(3.0)] {
                    for (low, high) in [(-10.0, -6.0), (0.0, 1.0), (-0.5, 0.5), (3.0, 9.0), (1.0, 0.0)] {
                        let asked = Asked { min, max, step, log: None };
                        for scale in [Scale::new(low, high, true, 10, asked), Scale::shares(low, high, 10, asked)] {
                            assert!(scale.min < scale.max && scale.step > 0.0, "{asked:?} {low} {high}: {scale:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn no_numbers_make_an_axis_long_or_endless() {
        for (low, high) in [(-1e100, 1e100), (1e-300, 2e-300), (1e99, 1e99), (0.0, 5e-324)] {
            for log in [None, Some(2.0), Some(1000.0), Some(f64::NAN)] {
                for step in [None, Some(1e-300), Some(1e300), Some(-1.0)] {
                    let scale = Scale::new(low, high, false, 10, Asked { step, log, ..Asked::default() });
                    assert!(scale.steps().len() <= MOST_STEPS + 1, "{scale:?}");
                    assert!(scale.at(high).is_finite() && scale.at(low).is_finite(), "{scale:?}");
                }
            }
        }
    }
}
