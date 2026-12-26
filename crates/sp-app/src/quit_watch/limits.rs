//! How long a quit may take once everything is saved (see `quit_watch`). In a file of its own, as the
//! tests of the whole app read it too.

use std::time::Duration;

/// How long the letting go, and then the program's own end, may each take. Of 1,492 quits in the
/// test machines' logs (up to 24 December 2026) all but three took less than 0.6 s, and the longest,
/// on a computer kept busy, 4.5 s. Less than a start waits for a copy that doesn't answer
/// (`one_copy::ASK_WITHIN`).
pub const WITHIN: Duration = Duration::from_secs(8);
/// How long the letting go may take where the graphics draw in software. A start made meanwhile waits
/// for it (`one_copy`).
pub const WITHIN_IN_SOFTWARE: Duration = Duration::from_secs(45);
/// How long Windows' taskkill may take to end the program (`quit_watch::end_now`).
pub const TASKKILL_WITHIN: Duration = Duration::from_secs(5);

/// How long the letting go may take.
pub const fn letting_go(software: bool) -> Duration {
    if software { WITHIN_IN_SOFTWARE } else { WITHIN }
}

/// The longest it can all take: the letting go, the program's own end, and its being ended.
pub const fn at_most(software: bool) -> Duration {
    Duration::from_secs(letting_go(software).as_secs() + WITHIN.as_secs() + TASKKILL_WITHIN.as_secs())
}
