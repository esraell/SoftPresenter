//! Plays a quiet tone through the computer's sound output for some seconds, to watch what
//! the output's own thread does meanwhile: `sound_hold [seconds]`.
//!
//! It is how the sound thread's endless poll error on Linux was brought on and its repair
//! shown: stop this program for a second (`kill -STOP`, then `kill -CONT`), so that the sound
//! card runs dry while its thread waits, and read that thread's share of a processor
//! (`top -H -p <pid>`) before and after. With `SOFTPRESENTER_QUIET` set nothing is heard.
//!
//! Each second it says how far the tone has been played against the time since it began:
//! "behind" is how far its sound trails the computer's clock, which a video's pictures go by.
//! It stays where it was after a stop if the sound goes on from where it would have been.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// A quiet tone, one channel, counting the samples played.
struct Tone {
    rate: u32,
    played: Arc<AtomicU64>,
}

impl Iterator for Tone {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let at = self.played.fetch_add(1, Ordering::Relaxed);
        let phase = (at % u64::from(self.rate)) as f32 / self.rate as f32;
        Some((phase * 440.0 * std::f32::consts::TAU).sin() * 0.05)
    }
}

impl rodio::Source for Tone {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        1
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

fn main() {
    let seconds = std::env::args().nth(1).and_then(|said| said.parse().ok()).unwrap_or(30);
    let output = match sp_video::sound::Output::open() {
        Ok(output) => output,
        Err(problem) => {
            eprintln!("the sound output did not open: {problem}");
            std::process::exit(1);
        }
    };
    let (rate, played) = (output.rate(), Arc::new(AtomicU64::new(0)));
    let began = Instant::now();
    output.mixer().add(Tone { rate, played: played.clone() });
    println!("pid {}: a tone at {rate} samples a second, for {seconds} s", std::process::id());
    for second in 1..=seconds {
        let due = began + Duration::from_secs(second);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        let wall = began.elapsed().as_secs_f64();
        let sound = played.load(Ordering::Relaxed) as f64 / f64::from(rate);
        let unheard =
            output.gone().map_or_else(String::new, |gone| format!(", with no output for {:.1} s", gone.as_secs_f64()));
        println!("{wall:6.2} s: played {sound:7.3} s, behind {:+.3} s{unheard}", wall - sound);
    }
}
