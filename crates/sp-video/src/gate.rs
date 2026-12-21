//! Whether a video with sound, asked to play, is told to play at once or waits for the sound's
//! output first, apart from the player itself: what it was asked, what its player was told, and
//! when its sound last ran. The system's player on a Mac decides with it (see `mac::OutputWait`
//! for the wait), and so does the test engine standing in for that player.

use std::time::{Duration, Instant};

/// The output seen running this recently still runs (the output check keeps it running a second
/// after it is seen, and a player's own sound stopped this recently left it running), so a video
/// asked to play just after is told to play at once.
pub(crate) const OUTPUT_STILL_RUNS: Duration = Duration::from_millis(500);

/// What a video was asked to do, and what its player was told.
#[derive(Default)]
pub(crate) struct Gate {
    /// It has a sound track: then it may have to wait for the output.
    has_sound: bool,
    /// Asked to play, and not paused or played to its end since: what `playing` says.
    to_play: bool,
    /// The player itself has been told to play, and not stopped since.
    told: bool,
    /// Played to its end (not looping), and not moved since.
    ended: bool,
    /// When the player last stopped playing its sound (paused, or at its end): the output still
    /// ran then.
    sound_stopped: Option<Instant>,
    /// When the sound's output was seen running from outside (as the player was made after a
    /// wait, or by the video it takes over from), for the next `play` only.
    output_seen: Option<Instant>,
}

impl Gate {
    pub(crate) fn new(has_sound: bool) -> Gate {
        Gate { has_sound, ..Gate::default() }
    }

    /// Asked to play at `now`: whether the player is told at once (true), or waits for the
    /// sound's output to be seen running first. At once without sound, when it plays already,
    /// when its own sound stopped a moment ago (a pass of a ranged loop, a pause and play), or
    /// when the output was seen running a moment ago.
    pub(crate) fn play(&mut self, now: Instant) -> bool {
        self.to_play = true;
        let seen = self.output_seen.take().is_some_and(|seen| now.saturating_duration_since(seen) < OUTPUT_STILL_RUNS);
        !self.has_sound || self.sound_runs(now) || seen
    }

    /// The player has been told to play.
    pub(crate) fn told(&mut self) {
        self.told = true;
    }

    /// The player stops at `now`: paused, or played to its `end`. Either way it waits to be asked
    /// to play again, also once moved.
    pub(crate) fn stop(&mut self, now: Instant, end: bool) {
        if self.told {
            self.sound_stopped = Some(now);
        }
        self.to_play = false;
        self.told = false;
        self.ended |= end;
    }

    /// It was moved (a seek, going round): no longer at its end.
    pub(crate) fn moved(&mut self) {
        self.ended = false;
    }

    /// Whether it plays, as it was asked: also while it waits for the sound's output.
    pub(crate) fn playing(&self) -> bool {
        self.to_play && !self.ended
    }

    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    /// Whether its sound plays at `now`, or stopped a moment before (at its end, just before the
    /// video lined up takes over): so the sound's output runs.
    pub(crate) fn plays_sound(&self, now: Instant) -> bool {
        self.has_sound && self.sound_runs(now)
    }

    /// The sound's output was seen running at `now`: the next `play` doesn't wait for it.
    pub(crate) fn output_seen_running(&mut self, now: Instant) {
        self.output_seen = Some(now);
    }

    fn sound_runs(&self, now: Instant) -> bool {
        self.told || self.sound_stopped.is_some_and(|at| now.saturating_duration_since(at) < OUTPUT_STILL_RUNS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOMENT: Duration = Duration::from_millis(100);

    /// A video with sound waits for the sound's output when asked to play, unless it plays
    /// already, its own sound stopped a moment ago, or the output was seen running a moment ago
    /// (as it was made after a wait, or by the video it takes over from, so a hand-over has no
    /// gap). A silent one never waits.
    #[test]
    fn a_video_with_sound_waits_for_the_output_unless_it_runs_or_ran_a_moment_ago() {
        let now = Instant::now();
        assert!(!Gate::new(true).play(now), "with sound, nothing seen running: it waits");
        assert!(Gate::new(false).play(now), "silent");
        let mut playing = Gate::new(true);
        playing.told();
        assert!(playing.play(now), "playing already");
        let mut seen = Gate::new(true);
        seen.output_seen_running(now - MOMENT);
        assert!(seen.play(now), "seen a moment ago");
        assert!(!seen.play(now), "seen once, for one play only");
        let mut long_ago = Gate::new(true);
        long_ago.output_seen_running(now - OUTPUT_STILL_RUNS);
        assert!(!long_ago.play(now), "seen too long ago");
    }

    /// A ranged loop is paused at each pass's end and played again from its start point: its
    /// sound stopped a moment ago, so it doesn't wait again (each pass held its first picture
    /// while the output was looked at once more). Nor does a pause and play a moment apart. A
    /// longer pause waits, as the output may have stopped meanwhile.
    #[test]
    fn a_pass_of_a_ranged_loop_or_a_quick_pause_doesnt_wait_for_the_output_again() {
        let now = Instant::now();
        let mut pass = Gate::new(true);
        assert!(!pass.play(now));
        pass.told();
        pass.stop(now, true);
        pass.moved();
        assert!(pass.play(now + MOMENT), "the next pass, a moment after its sound stopped");
        let mut paused = Gate::new(true);
        paused.play(now);
        paused.told();
        paused.stop(now, false);
        assert!(paused.play(now + MOMENT), "played again a moment after the pause");
        let mut long_pause = Gate::new(true);
        long_pause.play(now);
        long_pause.told();
        long_pause.stop(now, false);
        assert!(!long_pause.play(now + OUTPUT_STILL_RUNS), "played again long after the pause: it waits");
    }

    /// A video played to its end isn't playing, also once moved (a seek, a loop switched on):
    /// it waits to be asked to play, as after a pause. (Said to be playing, it stood still at
    /// the seek while its time was counted as played.) Its sound stopped there a moment ago, so
    /// the output still runs for the video that takes over.
    #[test]
    fn a_video_played_to_its_end_waits_to_be_asked_to_play_also_once_moved() {
        let now = Instant::now();
        let mut gate = Gate::new(true);
        gate.play(now);
        gate.told();
        assert!(gate.playing() && gate.plays_sound(now));
        gate.stop(now, true);
        assert!(!gate.playing() && gate.ended());
        gate.moved();
        assert!(!gate.playing(), "moved after its end, it stays still until asked to play");
        assert!(gate.plays_sound(now + MOMENT), "its sound stopped a moment ago");
        assert!(!gate.plays_sound(now + OUTPUT_STILL_RUNS));
        let mut never_told = Gate::new(true);
        never_told.play(now);
        never_told.stop(now, false);
        assert!(!never_told.playing() && !never_told.ended() && !never_told.plays_sound(now), "no sound ran");
        assert!(!Gate::new(false).plays_sound(now), "silent");
    }
}
