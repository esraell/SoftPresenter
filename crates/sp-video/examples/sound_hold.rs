//! Plays a quiet tone through the computer's sound output for some seconds, to watch what
//! the output's own thread does meanwhile: `sound_hold [seconds]`.
//!
//! It is how the sound thread's endless poll error on Linux was brought on and its repair
//! shown: stop this program for a second (`kill -STOP`, then `kill -CONT`), so that the sound
//! card runs dry while its thread waits, and read that thread's share of a processor
//! (`top -H -p <pid>`) before and after. With `SOFTPRESENTER_QUIET` set nothing is heard.

use std::time::Duration;

use rodio::Source;

fn main() {
    let seconds = std::env::args().nth(1).and_then(|said| said.parse().ok()).unwrap_or(30);
    let output = match sp_video::sound::Output::open() {
        Ok(output) => output,
        Err(problem) => {
            eprintln!("the sound output did not open: {problem}");
            std::process::exit(1);
        }
    };
    output.mixer().add(rodio::source::SineWave::new(440.0).amplify(0.05));
    println!("pid {}: a tone at {} samples a second, for {seconds} s", std::process::id(), output.rate());
    std::thread::sleep(Duration::from_secs(seconds));
}
