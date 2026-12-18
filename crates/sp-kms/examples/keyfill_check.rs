//! Lights a fill and its key on two outputs through the crate's own pair
//! (`Screen::open_pair`) and measures how they leave together: for a Raspberry Pi whose two
//! HDMI outputs feed a video switcher's fill and key inputs. Run it with no other program on
//! the displays.
//!
//! keyfill_check FILL KEY [FORMAT] [SECONDS]
//!
//! FILL and KEY are connectors' names ("HDMI-A-1"), FORMAT a format's name ("1080p23.98",
//! "1080p60", "auto"; nothing: the usual mode). For SECONDS (20) it shows a lower third, a
//! dissolve to another, and a clear screen in turn, each begun at a moment of no relation to
//! the displays' refreshes; then it leaves the picture alone for five seconds. It prints:
//! - how the outputs were lit and how far apart their refreshes are;
//! - how many commits both answered, and how many they took a refresh or more apart;
//! - how long a picture took from being asked for to the refresh that showed it;
//! - how much of a processor the program used with nothing changing.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("keyfill_check drives Linux's display planes and runs on Linux only.");
}

#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = linux::run() {
        eprintln!("keyfill_check: {e}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::any::Any;
    use std::io;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use sp_kms::plan::{self, Format};
    use sp_kms::{Card, Pixels, Screen};

    type Picture = (Arc<Vec<u8>>, Arc<dyn Any + Send + Sync>);

    /// A lower third: a band across the lower part of the screen, soft at its edges, its
    /// colours multiplied by each pixel's alpha, clear everywhere else.
    fn lower_third(w: usize, h: usize, colour: [u8; 3], left: usize) -> Picture {
        let mut bytes = vec![0u8; w * h * 4];
        let (top, bottom, right) = (h * 3 / 4, h * 9 / 10, w - w / 10);
        for y in top..bottom {
            for x in left..right {
                // Solid in the middle, fading over 32 pixels to each edge.
                let edge = (x - left).min(right - 1 - x).min(y - top).min(bottom - 1 - y).min(32) as u32;
                let alpha = edge * 255 / 32;
                let at = (y * w + x) * 4;
                for (value, colour) in bytes[at..at + 3].iter_mut().zip(colour) {
                    *value = (u32::from(colour) * alpha / 255) as u8;
                }
                bytes[at + 3] = alpha as u8;
            }
        }
        let bytes = Arc::new(bytes);
        (bytes.clone(), bytes)
    }

    fn pixels(picture: &Picture) -> Pixels<'_> {
        Pixels { bytes: &picture.0, held: &picture.1 }
    }

    /// The processor time this program has used so far, in seconds.
    fn processor_seconds() -> f64 {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
        let after = stat.rsplit_once(") ").map_or("", |(_, after)| after);
        let ticks: u64 = after.split(' ').skip(11).take(2).filter_map(|field| field.parse::<u64>().ok()).sum();
        ticks as f64 / 100.0
    }

    /// A small number that changes from call to call, with no library.
    fn scattered(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        *seed >> 33
    }

    /// Waits for the commit after `before` to reach the display; how long that was after `asked`.
    fn reached(screen: &Screen, before: u64, asked: Instant) -> Option<Duration> {
        let until = Instant::now() + Duration::from_millis(500);
        while Instant::now() < until {
            if let (flips, Some(at)) = screen.flipped()
                && flips > before
            {
                return Some(at.saturating_duration_since(asked));
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        None
    }

    pub fn run() -> io::Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let [fill_name, key_name, rest @ ..] = args.as_slice() else {
            return Err(io::Error::other("keyfill_check FILL KEY [FORMAT] [SECONDS]"));
        };
        let format = match rest.first() {
            Some(name) => Format::parse(name).ok_or_else(|| io::Error::other(format!("{name} is no format")))?,
            None => Format::Usual,
        };
        let seconds: u64 = rest.get(1).and_then(|said| said.parse().ok()).unwrap_or(20);
        let card = Card::open()?;
        card.set_formats(vec![(fill_name.clone(), format), (key_name.clone(), format)]);
        let displays = card.displays(true);
        let find = |name: &str| {
            displays
                .iter()
                .find(|display| display.name == name)
                .ok_or_else(|| io::Error::other(format!("{name} is not connected")))
        };
        let (fill, key) = (find(fill_name)?, find(key_name)?);
        println!("{} offers: {}", fill.name, card.formats_of(fill).join(" "));
        println!(
            "fill {} at {} (pixel clock {} kHz{}), key {} at {}",
            fill.name,
            fill.mode_words(),
            fill.clock,
            if fill.as_asked { "" } else { "; NOT the format asked for, which it does not offer" },
            key.name,
            key.mode_words()
        );
        let mut screen = Screen::open_pair(&card, fill, key)?;
        let (w, h) = (fill.w as usize, fill.h as usize);
        let period = Duration::from_micros(1_000_000_000 / u64::from(fill.millihertz.max(1)));
        let first = lower_third(w, h, [255, 255, 255], w / 10);
        let second = lower_third(w, h, [40, 120, 255], w / 3);
        let clear: Picture = {
            let bytes = Arc::new(vec![0u8; w * h * 4]);
            (bytes.clone(), bytes)
        };

        let lighting = Instant::now();
        screen.show(pixels(&first))?;
        let lit = lighting.elapsed();
        let facts = screen.pair().unwrap_or_default();
        println!(
            "lit in {:.0} ms, {} planes each; the key's refreshes are {} µs after the fill's, its output lit again {} \
             times{}",
            lit.as_secs_f64() * 1000.0,
            facts.planes,
            facts.phase_us.map_or("?".to_owned(), |phase| phase.to_string()),
            facts.lit_again,
            facts.trouble.as_ref().map_or(String::new(), |trouble| format!("; {trouble}"))
        );

        let mut seed = 0x5eed;
        let mut times: Vec<Duration> = Vec::new();
        let (mut cuts, mut steps, mut lost) = (0u64, 0u64, 0u64);
        let began = Instant::now();
        let busy_before = processor_seconds();
        let mut timed = |screen: &mut Screen, seed: &mut u64, picture: &Picture| -> io::Result<()> {
            // At a moment of no relation to the refreshes.
            std::thread::sleep(period * 2 + Duration::from_micros(scattered(seed) % period.as_micros() as u64));
            let (before, asked) = (screen.flipped().0, Instant::now());
            screen.show(pixels(picture))?;
            match reached(screen, before, asked) {
                Some(took) => times.push(took),
                None => lost += 1,
            }
            cuts += 1;
            Ok(())
        };
        while began.elapsed() < Duration::from_secs(seconds) {
            timed(&mut screen, &mut seed, &first)?;
            // A dissolve from the first to the second: two planes' alphas, one step a refresh.
            for step in 1..=24u8 {
                let t = f32::from(step) / 24.0;
                let Some(alphas) = plan::alphas(1.0 - t, t, [0.0; 3]) else { continue };
                if !screen.blends(alphas) {
                    break;
                }
                screen.blend(pixels(&first), pixels(&second), alphas)?;
                steps += 1;
            }
            timed(&mut screen, &mut seed, &second)?;
            timed(&mut screen, &mut seed, &clear)?;
        }
        let ran = began.elapsed().as_secs_f64();
        let busy = processor_seconds() - busy_before;
        let facts = screen.pair().unwrap_or_default();
        println!(
            "{cuts} pictures and {steps} dissolve steps in {ran:.1} s ({:.1}% of a processor): both outputs answered \
             {} commits; {} were taken a refresh or more apart; their answers' stamps were at most {} µs apart; {} \
             commits waited for a refresh to pass; {lost} pictures never reached the display",
            busy / ran * 100.0,
            facts.commits,
            facts.apart,
            facts.widest_us,
            facts.waited,
        );
        times.sort_unstable();
        if let (Some(least), Some(most)) = (times.first(), times.last()) {
            let ms = |took: &Duration| took.as_secs_f64() * 1000.0;
            let within = times.iter().filter(|took| **took <= period + Duration::from_micros(2000)).count();
            println!(
                "a picture asked for reached the outputs {:.1} to {:.1} ms later (middle {:.1}); one refresh is {:.1} \
                 ms; {within} of {} within one refresh and the 2 ms a commit may wait",
                ms(least),
                ms(most),
                ms(&times[times.len() / 2]),
                period.as_secs_f64() * 1000.0,
                times.len()
            );
        }
        // With nothing changing: nothing is committed, and nothing should run.
        let (idle_began, idle_before) = (Instant::now(), processor_seconds());
        std::thread::sleep(Duration::from_secs(5));
        let idle = (processor_seconds() - idle_before) / idle_began.elapsed().as_secs_f64();
        println!("with the picture left alone for 5 s: {:.2}% of a processor", idle * 100.0);
        Ok(())
    }
}
