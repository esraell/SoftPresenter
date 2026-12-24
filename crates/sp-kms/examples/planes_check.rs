//! A check of a box's display hardware by eye and by the clock, with no app: run it on the
//! console of a Linux box with no window system (`cargo run --release -p sp-kms --example
//! planes_check`). It shows red, then green, dissolves between them, fades through black, and
//! says how many of the display's refreshes each fade's steps reached.

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    use std::any::Any;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use sp_kms::plan::{SOLID, alphas};
    use sp_kms::{Card, Pixels, Screen};

    let card = Card::open()?;
    let displays = card.displays(true);
    for display in &displays {
        println!("{}: {} x {} at {} Hz", display.name, display.w, display.h, display.refresh);
    }
    let Some(display) = displays.first() else {
        println!("No display is connected.");
        return Ok(());
    };
    let mut screen = Screen::open(&card, display)?;
    let (w, h) = screen.size();
    let flat = |colour: [u8; 4]| Arc::new(colour.repeat((w * h) as usize));
    let (red_bytes, green_bytes) = (flat([255, 0, 0, 255]), flat([0, 255, 0, 255]));
    let (red_held, green_held): (Arc<dyn Any + Send + Sync>, Arc<dyn Any + Send + Sync>) =
        (red_bytes.clone(), green_bytes.clone());
    let red = Pixels { bytes: &red_bytes, held: &red_held };
    let green = Pixels { bytes: &green_bytes, held: &green_held };

    let began = Instant::now();
    screen.show(red)?;
    println!("The mode was set and red shown in {:.1} ms.", began.elapsed().as_secs_f64() * 1000.0);
    std::thread::sleep(Duration::from_secs(1));
    let began = Instant::now();
    screen.show(green)?;
    println!("Green was copied in and asked for in {:.2} ms.", began.elapsed().as_secs_f64() * 1000.0);
    std::thread::sleep(Duration::from_secs(1));
    let began = Instant::now();
    screen.show(red)?;
    println!("Red, in a buffer already, was asked for in {:.2} ms.", began.elapsed().as_secs_f64() * 1000.0);
    std::thread::sleep(Duration::from_secs(1));

    // A second of each: red to green as a dissolve, then green to red through black.
    let through_black = |amount: f32| {
        if amount < 0.5 { (1.0 - amount * 2.0, 0.0) } else { (0.0, amount * 2.0 - 1.0) }
    };
    let dissolve = |amount: f32| (1.0 - amount, amount);
    type Weights<'a> = &'a dyn Fn(f32) -> (f32, f32);
    let fades: [(&str, Pixels<'_>, Pixels<'_>, Weights<'_>); 2] =
        [("dissolve", red, green, &dissolve), ("fade through black", green, red, &through_black)];
    for (name, from, to, weights) in fades {
        let (began, mut steps, mut longest) = (Instant::now(), 0u32, Duration::ZERO);
        loop {
            let amount = began.elapsed().as_secs_f32().min(1.0);
            let (from_weight, to_weight) = weights(amount);
            let Some(step) = alphas(from_weight, to_weight, [0.0; 3]) else { break };
            if !screen.blends(step) {
                println!("The {name} can't be shown by planes here (lower alpha {}, upper {}).", step.from, step.to);
                break;
            }
            let asked = Instant::now();
            if let Err(e) = screen.blend(from, to, step) {
                let at = began.elapsed().as_secs_f64() * 1000.0;
                println!(
                    "Step {steps} of the {name} (alphas {} and {}, {at:.1} ms in) was refused: {e}",
                    step.from, step.to
                );
                break;
            }
            longest = longest.max(asked.elapsed());
            steps += 1;
            if amount >= 1.0 {
                break;
            }
        }
        println!(
            "The {name} showed {steps} steps in {:.0} ms of a display at {} Hz; the longest took {:.1} ms.",
            began.elapsed().as_secs_f64() * 1000.0,
            display.refresh,
            longest.as_secs_f64() * 1000.0
        );
        std::thread::sleep(Duration::from_secs(1));
    }
    // Half of each, held to be looked at: an even dark yellow all over.
    if let Some(half) = alphas(0.5, 0.5, [0.0; 3]).filter(|half| screen.blends(*half)) {
        screen.blend(red, green, half)?;
        println!("Half red and half green are held for five seconds (solid is {SOLID}).");
        std::thread::sleep(Duration::from_secs(5));
    }
    Ok(())
}
