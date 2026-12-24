//! Testing aid: SOFTPRESENTER_PRETEND_CAPTURE lists made-up capture devices by name
//! ("Pretend Camera|Pretend Card"), so the window that chooses an input, a tile and the whole
//! way a picture travels to the screens can be tried on a computer with no camera, and without
//! opening one that can see a room. Each sends a moving pattern, 1280 × 720 at 30 a second, in
//! the packed pixels most USB devices send.
//!
//! What a real device can do to the app, a made-up one does while a file named for it is in the
//! test copy's data folder, under `pretend-capture/`: `<name>.unplugged` (it isn't there),
//! `<name>.in-use` (another program holds it), `<name>.refused` (the person hasn't allowed
//! cameras) and `<name>.no-signal` (open, and sending nothing). A file named `access` there
//! stands for the person's answer about all of them: `not-asked` (opening one brings up the
//! question, a made-up one: the file then says `asking`), `asking`, `refused`, `restricted` or
//! `allowed`; read at each look, so a test can change the answer while the copy runs.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::{Access, Device, How, Matrix, Picture, Pixels, Problem, Read, Source, Stopper, System};

const WIDTH: usize = 1280;
const HEIGHT: usize = 720;
const EVERY: Duration = Duration::from_nanos(1_000_000_000 / 30);
/// What the ids of made-up devices start with: no real device's.
const ID: &str = "pretend:";

/// True for a made-up device's id.
pub fn is_pretend(id: &str) -> bool {
    id.starts_with(ID)
}

/// The made-up devices a test copy asked for.
pub(crate) struct Pretend {
    names: Vec<String>,
    folder: Option<PathBuf>,
}

impl Pretend {
    /// Those `SOFTPRESENTER_PRETEND_CAPTURE` names, in a test copy.
    pub(crate) fn asked() -> Option<Pretend> {
        // Testing aid: list made-up capture devices (see this module).
        let names = crate::testing_aid("SOFTPRESENTER_PRETEND_CAPTURE")?;
        let names: Vec<String> = names.split('|').filter(|name| !name.is_empty()).map(str::to_owned).collect();
        let folder = std::env::var_os("SOFTPRESENTER_DATA").map(|data| PathBuf::from(data).join("pretend-capture"));
        (!names.is_empty()).then_some(Pretend { names, folder })
    }

    /// Those named, answering by the files in `folder`: for tests.
    #[cfg(test)]
    pub(crate) fn of(names: &[&str], folder: PathBuf) -> Pretend {
        Pretend { names: names.iter().map(|&name| name.to_owned()).collect(), folder: Some(folder) }
    }

    fn says(&self, name: &str, what: &str) -> bool {
        says(self.folder.as_ref(), name, what)
    }
}

fn says(folder: Option<&PathBuf>, name: &str, what: &str) -> bool {
    folder.is_some_and(|folder| folder.join(format!("{name}.{what}")).exists())
}

/// The person's made-up answer, in the file `access`.
fn answer(folder: Option<&PathBuf>) -> Access {
    let said = folder.and_then(|folder| std::fs::read_to_string(folder.join("access")).ok());
    match said.as_deref().map(str::trim) {
        Some("not-asked") => Access::NotAsked,
        Some("asking") => Access::Asking,
        Some("refused") => Access::Refused,
        Some("restricted") => Access::Restricted,
        Some("allowed") => Access::Allowed,
        _ => Access::Unknown,
    }
}

impl System for Pretend {
    fn access(&self, _: bool) -> Access {
        answer(self.folder.as_ref())
    }

    fn ask(&self) {
        if self.access(false) == Access::NotAsked
            && let Some(folder) = &self.folder
        {
            let _ = std::fs::write(folder.join("access"), "asking");
            // As the system does, it tells once the question has been answered.
            let folder = folder.clone();
            std::thread::spawn(move || {
                while answer(Some(&folder)) == Access::Asking {
                    std::thread::sleep(Duration::from_millis(50));
                }
                crate::answered();
            });
        }
    }

    fn devices(&self) -> Vec<Device> {
        (self.names.iter().filter(|name| !self.says(name, "unplugged")))
            .map(|name| Device { id: format!("{ID}{name}"), name: name.clone(), how: How::Usb, sound: false })
            .collect()
    }

    fn open(&self, device: &Device) -> Result<Box<dyn Source>, Problem> {
        self.ask();
        self.access(false).problem().map_or(Ok(()), Err)?;
        if self.says(&device.name, "in-use") {
            return Err(Problem::InUse);
        }
        if self.says(&device.name, "refused") {
            return Err(Problem::Refused);
        }
        Ok(Box::new(Pattern {
            name: device.name.clone(),
            folder: self.folder.clone(),
            base: base(),
            chroma: vec![128; WIDTH * HEIGHT / 2],
            sent: 0,
            next: Instant::now(),
            stop: Arc::new(AtomicBool::new(false)),
        }))
    }
}

/// The still part of the pattern: bars of grey, lighter to the right.
fn base() -> Vec<u8> {
    let mut rows = vec![0u8; WIDTH * HEIGHT];
    for row in rows.as_chunks_mut::<WIDTH>().0 {
        for (x, luma) in row.iter_mut().enumerate() {
            *luma = 16 + (x * 8 / WIDTH * 24) as u8;
        }
    }
    rows
}

/// A made-up device, open: its pattern, with a white bar that moves 8 pixels a picture.
struct Pattern {
    name: String,
    folder: Option<PathBuf>,
    base: Vec<u8>,
    chroma: Vec<u8>,
    sent: usize,
    next: Instant,
    stop: Arc<AtomicBool>,
}

impl Source for Pattern {
    fn read(&mut self, on: &mut dyn FnMut(&Picture<'_>)) -> Read {
        let now = Instant::now();
        if self.next > now {
            std::thread::sleep(self.next - now);
        }
        self.next = self.next.max(now) + EVERY;
        if self.stop.load(Ordering::Relaxed) || says(self.folder.as_ref(), &self.name, "unplugged") {
            return Read::Gone;
        }
        if says(self.folder.as_ref(), &self.name, "in-use") {
            return Read::Failed(Problem::InUse);
        }
        // Taken back while it is open, as Windows does.
        if let Some(problem) = answer(self.folder.as_ref()).problem() {
            return Read::Failed(problem);
        }
        if says(self.folder.as_ref(), &self.name, "no-signal") {
            return Read::Nothing;
        }
        let taken = Instant::now();
        let mut rows = self.base.clone();
        let bar = self.sent * 8 % (WIDTH - 16);
        for row in rows.as_chunks_mut::<WIDTH>().0 {
            row[bar..bar + 16].fill(235);
        }
        self.sent += 1;
        let arrived = Instant::now();
        on(&Picture {
            width: WIDTH as u32,
            height: HEIGHT as u32,
            pixels: Pixels::TwoPlanes { luma: &rows, luma_pitch: WIDTH, chroma: &self.chroma, chroma_pitch: WIDTH },
            matrix: Matrix::Bt709,
            full_range: false,
            fallback: None,
            rate: Some((30, 1)),
            arrived,
            age: Some(arrived - taken),
            // The stand-in models a YUY2 device repacked by the system before delivery.
            format: "YUY2",
        });
        Read::Picture
    }

    fn stopper(&self) -> Stopper {
        let stop = Arc::clone(&self.stop);
        Box::new(move || stop.store(true, Ordering::Relaxed))
    }
}

/// A computer's devices as a test says they are, each open one handing on a small picture
/// when the test says so.
#[cfg(test)]
pub(crate) use scripted::Scripted;

#[cfg(test)]
mod scripted {
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use crate::{Device, How, Matrix, Picture, Pixels, Problem, Read, Source, Stopper, System};

    #[derive(Default)]
    struct Script {
        devices: Vec<Device>,
        fail_open: Option<Problem>,
        lacks: Option<Problem>,
        asked: usize,
        questions: usize,
        opened: usize,
        closed: usize,
        /// What tells the open device's read to hand on a picture (`true`) or that it has gone.
        tell: Option<Sender<bool>>,
    }

    /// The test's hold on the script.
    #[derive(Clone)]
    pub(crate) struct Scripted(Arc<Mutex<Script>>);

    impl Scripted {
        /// A computer with these devices (`(id, name)`): the hold, and the system to hand on.
        pub(crate) fn new(devices: &[(&str, &str)]) -> (Scripted, Scripted) {
            let script = Scripted(Arc::default());
            for (id, name) in devices {
                script.plug(id, name);
            }
            (script.clone(), script)
        }

        pub(crate) fn plug(&self, id: &str, name: &str) {
            let device = Device { id: id.to_owned(), name: name.to_owned(), how: How::Usb, sound: false };
            self.0.lock().unwrap().devices.push(device);
        }

        /// Takes the device out: it is listed no longer, and its read says it has gone.
        pub(crate) fn unplug(&self, id: &str) {
            let mut script = self.0.lock().unwrap();
            script.devices.retain(|device| device.id != id);
            if let Some(tell) = script.tell.take() {
                let _ = tell.send(false);
            }
        }

        pub(crate) fn fail_open(&self, problem: Option<Problem>) {
            self.0.lock().unwrap().fail_open = problem;
        }

        /// The computer lacks what its devices are read through.
        pub(crate) fn lack(&self, problem: Option<Problem>) {
            self.0.lock().unwrap().lacks = problem;
        }

        /// The open device hands on one picture.
        pub(crate) fn picture(&self) {
            let script = self.0.lock().unwrap();
            script.tell.as_ref().expect("a device is open").send(true).expect("its read is there");
        }

        pub(crate) fn asked(&self) -> usize {
            self.0.lock().unwrap().asked
        }

        /// How often the system was told to ask the person.
        pub(crate) fn questions(&self) -> usize {
            self.0.lock().unwrap().questions
        }

        pub(crate) fn opened(&self) -> usize {
            self.0.lock().unwrap().opened
        }

        /// Waits until every device opened has been closed.
        pub(crate) fn until_closed(&self) {
            let start = std::time::Instant::now();
            loop {
                let (opened, closed) = {
                    let script = self.0.lock().unwrap();
                    (script.opened, script.closed)
                };
                if opened == closed {
                    return;
                }
                assert!(start.elapsed() < Duration::from_secs(5), "{opened} opened, {closed} closed");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    impl System for Scripted {
        fn ask(&self) {
            self.0.lock().unwrap().questions += 1;
        }

        fn lacks(&self) -> Option<Problem> {
            self.0.lock().unwrap().lacks.clone()
        }

        fn devices(&self) -> Vec<Device> {
            let mut script = self.0.lock().unwrap();
            script.asked += 1;
            script.devices.clone()
        }

        fn open(&self, _: &Device) -> Result<Box<dyn Source>, Problem> {
            let mut script = self.0.lock().unwrap();
            if let Some(problem) = script.fail_open.clone() {
                return Err(problem);
            }
            script.opened += 1;
            let (tell, told) = channel();
            script.tell = Some(tell.clone());
            Ok(Box::new(Open { told, tell: Mutex::new(tell), script: self.clone() }))
        }
    }

    struct Open {
        told: Receiver<bool>,
        tell: Mutex<Sender<bool>>,
        script: Scripted,
    }

    impl Source for Open {
        fn read(&mut self, on: &mut dyn FnMut(&Picture<'_>)) -> Read {
            match self.told.recv_timeout(Duration::from_secs(10)) {
                Ok(true) => {
                    // 4 × 2, packed.
                    let rows = [128u8; 16];
                    on(&Picture {
                        width: 4,
                        height: 2,
                        pixels: Pixels::Packed { rows: &rows, pitch: 8, chroma_first: false },
                        matrix: Matrix::Bt601,
                        full_range: false,
                        fallback: None,
                        rate: Some((30, 1)),
                        arrived: std::time::Instant::now(),
                        age: None,
                        format: "YUY2",
                    });
                    Read::Picture
                }
                Ok(false) | Err(RecvTimeoutError::Disconnected) => Read::Gone,
                Err(RecvTimeoutError::Timeout) => Read::Nothing,
            }
        }

        fn stopper(&self) -> Stopper {
            let tell = self.tell.lock().unwrap().clone();
            Box::new(move || {
                let _ = tell.send(false);
            })
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            self.script.0.lock().unwrap().closed += 1;
        }
    }
}
