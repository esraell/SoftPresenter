//! Lists this computer's capture devices, or reads one for a few seconds and says what came:
//!
//!     probe list
//!     probe read "NDI Webcam Video" 5
//!     probe twice "NDI Webcam Video" 5      (two receivers of the one device)
//!     probe raw "NDI Webcam Video" 5        (pictures counted, none made colours)
//!
//! It opens only the device named, exactly: a camera can see a room.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Seen {
    count: u64,
    last: Option<Instant>,
    gaps: Vec<f64>,
    ages: Vec<f64>,
    converts: Vec<f64>,
    said: String,
}

fn middle(values: &mut [f64]) -> (f64, f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    values.sort_by(f64::total_cmp);
    (values[0], values[values.len() / 2], values[values.len() - 1])
}

fn receive(name: &str, id: &str, convert: bool) -> (sp_capture::Incoming, Arc<Mutex<Seen>>) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let own = Arc::clone(&seen);
    let incoming = sp_capture::Incoming::start(id, name, move |picture| {
        let mut seen = own.lock().unwrap();
        seen.count += 1;
        if let Some(last) = seen.last {
            seen.gaps.push(picture.arrived.duration_since(last).as_secs_f64() * 1000.0);
        }
        seen.last = Some(picture.arrived);
        if let Some(age) = picture.age {
            seen.ages.push(age.as_secs_f64() * 1000.0);
        }
        if convert {
            let start = Instant::now();
            let rgba = picture.rgba();
            seen.converts.push(start.elapsed().as_secs_f64() * 1000.0);
            if seen.count == 30 {
                let middle = rgba.as_ref().map(|rgba| {
                    let at = (picture.height as usize / 2 * picture.width as usize + picture.width as usize / 2) * 4;
                    (rgba.len(), rgba[at], rgba[at + 1], rgba[at + 2])
                });
                seen.said.push_str(&format!(" middle pixel of picture 30: {middle:?};"));
            }
        }
        if seen.count == 1 {
            seen.said.push_str(&format!(
                " {} x {} {} rate {:?} matrix {:?};",
                picture.width, picture.height, picture.format, picture.rate, picture.matrix
            ));
        }
    });
    (incoming, seen)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start = Instant::now();
    let devices = sp_capture::devices();
    println!("{} device(s), listed in {:.1} ms", devices.len(), start.elapsed().as_secs_f64() * 1000.0);
    for device in &devices {
        println!("  {:?} {:?} sound={} id={}", device.name, device.how, device.sound, device.id);
    }
    let again = Instant::now();
    let _ = sp_capture::devices();
    println!("listed again in {:.1} ms", again.elapsed().as_secs_f64() * 1000.0);
    let (Some(what), Some(name)) = (args.first(), args.get(1)) else { return };
    let seconds: u64 = args.get(2).and_then(|n| n.parse().ok()).unwrap_or(5);
    let Some(device) = devices.iter().find(|device| device.name == *name) else {
        println!("no device named exactly {name:?}");
        return;
    };
    let opened = Instant::now();
    let (first, seen) = receive(&device.name, &device.id, what != "raw");
    let second = (what == "twice").then(|| receive(&device.name, &device.id, false));
    let mut first_at = None;
    while opened.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(5));
        if first_at.is_none() && seen.lock().unwrap().count > 0 {
            first_at = Some(opened.elapsed());
            println!("first picture after {:.0} ms", opened.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let mut seen = seen.lock().unwrap();
    println!("state {:?}, {} pictures in {seconds} s;{}", first.state(), seen.count, seen.said);
    println!("  between pictures (ms): least/middle/most {:?}", middle(&mut seen.gaps));
    println!("  age at arrival, by the driver's stamp (ms): {:?} of {}", middle(&mut seen.ages), seen.ages.len());
    println!("  to four bytes a pixel (ms): {:?}", middle(&mut seen.converts));
    if let Some((second, seen)) = second {
        println!("second receiver: state {:?}, {} pictures", second.state(), seen.lock().unwrap().count);
        drop(second);
    }
    let closing = Instant::now();
    drop(first);
    std::thread::sleep(Duration::from_millis(500));
    println!("let go ({:.0} ms after the drop the program goes on)", closing.elapsed().as_secs_f64() * 1000.0);
}
