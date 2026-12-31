//! The one wait of the tests that ask whether the app is right, not whether it is fast: for the
//! thing itself, looked for again and again. Its limit only ends a test whose thing never comes.

use std::time::{Duration, Instant};

/// Far longer than anything waited for takes, also where the processor draws and one drawing of the
/// window has taken over ten seconds. How fast the app must be is another test's matter
/// (`speed-tests.txt`).
pub const GENEROUS: Duration = Duration::from_secs(90);

/// Looks until `look` gives something, and hands that over. After `within` the test fails with what
/// `look` said last and what `context` tells (the end of the app's log).
pub fn until<T>(within: Duration, context: impl Fn() -> String, mut look: impl FnMut() -> Result<T, String>) -> T {
    let began = Instant::now();
    loop {
        match look() {
            Ok(found) => return found,
            Err(said) => assert!(began.elapsed() < within, "{said}: not within {within:?}{}", context()),
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
