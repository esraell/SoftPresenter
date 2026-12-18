//! Tries a real Stream Deck through `sp-streamdeck` alone, with no SoftPresenter running:
//!
//! ```text
//! probe                      lists the decks plugged in, with the serial number each gives
//! probe fill                 puts a coloured picture on every key, and says how long it took
//! probe pictures FOLDER      puts FOLDER/key-00.jpg, key-01.jpg… on the keys as they are
//! probe listen SECONDS       prints each key pressed or let go, and how long after the
//!                            report was read
//! probe brightness PERCENT   sets how bright the keys are
//! probe reset                shows the deck's own logo again
//! ```
//!
//! Several may follow each other: `probe fill listen 20 reset`.

use std::time::{Duration, Instant};

use sp_streamdeck::{Deck, Model, changes};

/// A key's picture: one flat colour with a lighter corner, so a picture the wrong way up shows.
fn picture(model: &Model, key: usize) -> Vec<u8> {
    let size = model.key_size;
    let (column, row) = ((key % model.columns) as u32, (key / model.columns) as u32);
    let colour = [(40 + column * 215 / model.columns as u32) as u8, (60 + row * 190 / model.rows as u32) as u8, 150];
    let mut drawn = image::RgbImage::from_pixel(size, size, image::Rgb(colour));
    for y in 0..size / 4 {
        for x in 0..size / 4 {
            drawn.put_pixel(x, y, image::Rgb([255, 255, 255]));
        }
    }
    let mut drawn = image::DynamicImage::ImageRgb8(drawn);
    if model.flip.0 {
        drawn = drawn.fliph();
    }
    if model.flip.1 {
        drawn = drawn.flipv();
    }
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&drawn).expect("a JPEG");
    jpeg
}

fn main() -> std::io::Result<()> {
    let found = sp_streamdeck::find();
    if found.is_empty() {
        println!("No Stream Deck is plugged in.");
        return Ok(());
    }
    let asked: Vec<String> = std::env::args().skip(1).collect();
    for one in &found {
        println!("{}: {} (product {:04x}, serial {})", one.path.display(), one.name, one.product, one.serial);
        let mut deck = match Deck::open(one) {
            Ok(deck) => deck,
            Err(error) => {
                println!("  not opened: {error}");
                continue;
            }
        };
        let model = deck.model;
        println!(
            "  {}: {} keys ({} by {}), pictures {} px",
            model.name, model.keys, model.columns, model.rows, model.key_size
        );
        let serial = deck.serial()?;
        println!(
            "  it gives the serial {serial} ({}) and the firmware {}",
            if serial == one.serial { "the same" } else { "ANOTHER" },
            deck.firmware()?
        );
        let mut words = asked.iter();
        while let Some(word) = words.next() {
            match word.as_str() {
                "fill" => {
                    let pictures: Vec<Vec<u8>> = (0..model.keys).map(|key| picture(model, key)).collect();
                    let bytes: usize = pictures.iter().map(Vec::len).sum();
                    let began = Instant::now();
                    for (key, jpeg) in pictures.iter().enumerate() {
                        deck.set_key(key, jpeg)?;
                    }
                    let took = began.elapsed();
                    println!(
                        "  fill: {} keys, {bytes} bytes, in {:.1} ms ({:.2} ms a key)",
                        model.keys,
                        took.as_secs_f64() * 1e3,
                        took.as_secs_f64() * 1e3 / model.keys as f64
                    );
                }
                "pictures" => {
                    let folder = std::path::PathBuf::from(words.next().expect("a folder"));
                    let began = Instant::now();
                    let mut sent = 0;
                    for key in 0..model.keys {
                        if let Ok(jpeg) = std::fs::read(folder.join(format!("key-{key:02}.jpg"))) {
                            deck.set_key(key, &jpeg)?;
                            sent += 1;
                        }
                    }
                    println!("  pictures: {sent} keys in {:.1} ms", began.elapsed().as_secs_f64() * 1e3);
                }
                "listen" => {
                    let seconds: u64 = words.next().and_then(|word| word.parse().ok()).expect("seconds");
                    let mut reader = deck.another()?;
                    let (send, heard) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let mut before = Vec::new();
                        while let Ok(read) = reader.read_keys() {
                            let at = Instant::now();
                            let Some(now) = read else { continue };
                            let changed = changes(&before, &now);
                            before = now;
                            if send.send((at, changed)).is_err() {
                                break;
                            }
                        }
                    });
                    println!("  listening for {seconds} s…");
                    let until = Instant::now() + Duration::from_secs(seconds);
                    let mut count = 0;
                    while let Ok((at, changed)) = heard.recv_timeout(until.saturating_duration_since(Instant::now())) {
                        let after = at.elapsed();
                        for change in changed {
                            count += 1;
                            println!(
                                "  key {} {}, handed over {:.0} µs after its report was read",
                                change.key,
                                if change.down { "pressed" } else { "let go" },
                                after.as_secs_f64() * 1e6
                            );
                        }
                    }
                    println!("  heard {count} changes");
                }
                "brightness" => {
                    let percent: u8 = words.next().and_then(|word| word.parse().ok()).expect("a percentage");
                    deck.set_brightness(percent)?;
                    println!("  brightness: {percent}");
                }
                "reset" => {
                    deck.reset()?;
                    println!("  reset: the deck shows its own logo");
                }
                other => println!("  (not understood: {other})"),
            }
        }
    }
    Ok(())
}
