//! A check of whether a display's pipeline keeps up with three full-screen planes, outside the
//! app: a video's picture on the lowest plane (a new one at every refresh), another video's
//! picture on a plane over it whose alpha changes at every refresh (the picture a dissolve
//! between two videos starts from), and a slide with see-through pixels on top. It counts the
//! refreshes that took longer than one and a half, and says what the display answered.
//!
//! ```text
//! three_planes_check [--two] [--bottom WxH] [--frames N]
//! ```
//!
//! `--two` leaves the middle plane off (to compare); `--bottom` gives the lowest plane's
//! picture another size, scaled to the display (default 1920x1080). The two videos' planes are
//! read with different colour standards. It takes the card, so it runs where nothing else
//! draws on it. On a Raspberry Pi, read `/sys/kernel/debug/dri/*/hvs_underrun` before and
//! after: the display controller counts there the refreshes it could not compose in time.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("three_planes_check runs on Linux only");
}

#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = linux::run() {
        eprintln!("three_planes_check: {e}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsFd, BorrowedFd};
    use std::time::Duration;

    use drm::Device as _;
    use drm::buffer::{Buffer as _, DrmFourcc, DrmModifier, PlanarBuffer};
    use drm::control::dumbbuffer::DumbBuffer;
    use drm::control::{
        AtomicCommitFlags, Device as _, Event, FbCmd2Flags, PlaneType, ResourceHandle, connector, property,
    };

    struct Dev(File);

    impl AsFd for Dev {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
    }
    impl drm::Device for Dev {}
    impl drm::control::Device for Dev {}

    fn other(said: impl Into<String>) -> io::Error {
        io::Error::other(said.into())
    }

    type Named = Vec<(String, property::Info, u64)>;

    fn properties<H: ResourceHandle>(dev: &Dev, handle: H) -> io::Result<Named> {
        let set = dev.get_properties(handle)?;
        let mut named = Vec::new();
        for (&id, &value) in &set {
            let info = dev.get_property(id)?;
            named.push((info.name().to_string_lossy().into_owned(), info, value));
        }
        Ok(named)
    }

    fn id_of(named: &Named, name: &str) -> io::Result<u32> {
        named
            .iter()
            .find(|(has, ..)| has == name)
            .map(|(_, info, _)| info.handle().into())
            .ok_or_else(|| other(format!("no {name} property")))
    }

    fn choice(named: &Named, name: &str, wanted: &str) -> io::Result<(u32, u64)> {
        let (_, info, _) =
            named.iter().find(|(has, ..)| has == name).ok_or_else(|| other(format!("no {name} property")))?;
        let property::ValueType::Enum(values) = info.value_type() else {
            return Err(other(format!("{name} is no choice")));
        };
        let (_, names) = values.values();
        let value = names.iter().find(|has| has.name().to_bytes() == wanted.as_bytes()).map(|has| has.value());
        Ok((info.handle().into(), value.ok_or_else(|| other(format!("{name} has no {wanted}")))?))
    }

    /// NV12 in one buffer of bytes: lines of `size.0`, the colour pairs after the last line.
    struct Nv12(DumbBuffer, (u32, u32));

    impl PlanarBuffer for Nv12 {
        fn size(&self) -> (u32, u32) {
            self.1
        }
        fn format(&self) -> DrmFourcc {
            DrmFourcc::Nv12
        }
        fn modifier(&self) -> Option<DrmModifier> {
            None
        }
        fn pitches(&self) -> [u32; 4] {
            [self.0.pitch(), self.0.pitch(), 0, 0]
        }
        fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
            [Some(self.0.handle()), Some(self.0.handle()), None, None]
        }
        fn offsets(&self) -> [u32; 4] {
            [0, self.0.pitch() * self.1.1, 0, 0]
        }
    }

    #[derive(Default)]
    struct Request(Vec<u32>, Vec<u32>, Vec<u32>, Vec<u64>);

    impl Request {
        fn set(&mut self, object: u32, property: u32, value: u64) {
            if self.0.last() == Some(&object) {
                *self.1.last_mut().expect("an object has a count") += 1;
            } else {
                self.0.push(object);
                self.1.push(1);
            }
            self.2.push(property);
            self.3.push(value);
        }

        fn commit(&mut self, dev: &Dev, flags: AtomicCommitFlags) -> io::Result<()> {
            drm_ffi::mode::atomic_commit(dev.as_fd(), flags.bits(), &mut self.0, &mut self.1, &mut self.2, &mut self.3)
        }
    }

    /// A video's picture of one grey, of a size.
    fn video(dev: &Dev, size: (u32, u32), grey: u8) -> io::Result<u32> {
        let mut buffer = dev.create_dumb_buffer((size.0, size.1 + size.1.div_ceil(2)), DrmFourcc::R8, 8)?;
        let luma = (buffer.pitch() * size.1) as usize;
        let mut map = dev.map_dumb_buffer(&mut buffer)?;
        map[..luma].fill(grey);
        map[luma..].fill(128);
        drop(map);
        Ok(dev.add_planar_framebuffer(&Nv12(buffer, size), FbCmd2Flags::empty())?.into())
    }

    /// Lays a plane: its picture, the CRTC, where it lies, and the part of the picture shown.
    fn lay(request: &mut Request, plane: u32, named: &Named, fb: u32, crtc: u32, from: (u32, u32), onto: (u32, u32)) {
        let values = [
            ("FB_ID", u64::from(fb)),
            ("CRTC_ID", u64::from(crtc)),
            ("SRC_X", 0),
            ("SRC_Y", 0),
            ("SRC_W", u64::from(from.0) << 16),
            ("SRC_H", u64::from(from.1) << 16),
            ("CRTC_X", 0),
            ("CRTC_Y", 0),
            ("CRTC_W", u64::from(onto.0)),
            ("CRTC_H", u64::from(onto.1)),
        ];
        for (name, value) in values {
            if let Ok(id) = id_of(named, name) {
                request.set(plane, id, value);
            }
        }
    }

    pub(super) fn run() -> io::Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let two = args.iter().any(|arg| arg == "--two");
        let after = |name: &str| args.iter().position(|arg| arg == name).and_then(|at| args.get(at + 1));
        let frames: u32 = after("--frames").and_then(|n| n.parse().ok()).unwrap_or(300);
        let bottom_size = after("--bottom")
            .and_then(|size| size.split_once('x'))
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
            .unwrap_or((1920, 1080));

        let mut found = None;
        for n in 0..8 {
            let Ok(file) = File::options().read(true).write(true).open(format!("/dev/dri/card{n}")) else {
                continue;
            };
            let dev = Dev(file);
            if dev.resource_handles().is_ok_and(|resources| !resources.connectors().is_empty()) {
                found = Some(dev);
                break;
            }
        }
        let dev = found.ok_or_else(|| other("no card with a display connector"))?;
        dev.set_client_capability(drm::ClientCapability::UniversalPlanes, true)?;
        dev.set_client_capability(drm::ClientCapability::Atomic, true)?;
        let resources = dev.resource_handles()?;
        let connector = resources
            .connectors()
            .iter()
            .filter_map(|&handle| dev.get_connector(handle, false).ok())
            .find(|connector| connector.state() == connector::State::Connected)
            .ok_or_else(|| other("no display is connected"))?;
        let mode = connector
            .modes()
            .iter()
            .find(|mode| mode.size() == (1920, 1080) && mode.vrefresh() == 60)
            .or(connector.modes().first())
            .copied()
            .ok_or_else(|| other("the display has no mode"))?;
        let size = (u32::from(mode.size().0), u32::from(mode.size().1));
        let crtc = connector
            .current_encoder()
            .and_then(|encoder| dev.get_encoder(encoder).ok()?.crtc())
            .or_else(|| {
                let encoder = dev.get_encoder(*connector.encoders().first()?).ok()?;
                resources.filter_crtcs(encoder.possible_crtcs()).first().copied()
            })
            .ok_or_else(|| other("no display pipeline"))?;
        let crtc_id = u32::from(crtc);

        let (mut primary, mut overlays) = (None, Vec::new());
        for handle in dev.plane_handles()? {
            let info = dev.get_plane(handle)?;
            if !resources.filter_crtcs(info.possible_crtcs()).contains(&crtc) {
                continue;
            }
            let named = properties(&dev, handle)?;
            let kind = named.iter().find(|(name, ..)| name == "type").map(|&(_, _, value)| value);
            let nv12 = info.formats().contains(&(DrmFourcc::Nv12 as u32));
            let alpha = id_of(&named, "alpha").is_ok();
            if kind == Some(PlaneType::Primary as u64) && primary.is_none() {
                println!("primary plane {}: NV12 {nv12}, alpha {alpha}", u32::from(handle));
                primary = Some((u32::from(handle), named));
            } else if kind == Some(PlaneType::Overlay as u64) && nv12 && alpha && overlays.len() < 2 {
                println!("overlay plane {}: NV12 {nv12}, alpha {alpha}", u32::from(handle));
                overlays.push((u32::from(handle), named));
            }
        }
        let (bottom, bottom_named) = primary.ok_or_else(|| other("no primary plane"))?;
        if overlays.len() < 2 {
            return Err(other("fewer than two overlay planes that take NV12 and have an alpha"));
        }
        let (top, top_named) = overlays.remove(1);
        let (middle, middle_named) = overlays.remove(0);

        // The slide: clear, with a solid white band (colours multiplied by their alpha).
        let mut slide = dev.create_dumb_buffer(size, DrmFourcc::Argb8888, 32)?;
        let pitch = slide.pitch() as usize;
        let mut map = dev.map_dumb_buffer(&mut slide)?;
        map.fill(0);
        for row in 800..900.min(size.1 as usize) {
            map[row * pitch..row * pitch + size.0 as usize * 4].fill(255);
        }
        drop(map);
        let slide_fb: u32 = dev.add_framebuffer(&slide, 32, 32)?.into();
        let below = [video(&dev, bottom_size, 60)?, video(&dev, bottom_size, 90)?];
        let kept = video(&dev, size, 200)?;

        let property::Value::Blob(blob) = dev.create_property_blob(&mode)? else {
            return Err(other("the mode could not be handed to the driver"));
        };
        let connector_named = properties(&dev, connector.handle())?;
        let crtc_named = properties(&dev, crtc)?;
        let mut request = Request::default();
        request.set(connector.handle().into(), id_of(&connector_named, "CRTC_ID")?, u64::from(crtc_id));
        request.set(crtc_id, id_of(&crtc_named, "MODE_ID")?, blob);
        request.set(crtc_id, id_of(&crtc_named, "ACTIVE")?, 1);
        lay(&mut request, bottom, &bottom_named, below[0], crtc_id, bottom_size, size);
        // (A primary plane's place under the others is fixed: 0, below every overlay's.)
        let (encoding, bt709) = choice(&bottom_named, "COLOR_ENCODING", "ITU-R BT.709 YCbCr")?;
        request.set(bottom, encoding, bt709);
        let middle_alpha = id_of(&middle_named, "alpha")?;
        if !two {
            lay(&mut request, middle, &middle_named, kept, crtc_id, size, size);
            request.set(middle, id_of(&middle_named, "zpos")?, 2);
            request.set(middle, middle_alpha, 0xffff);
            let (encoding, bt601) = choice(&middle_named, "COLOR_ENCODING", "ITU-R BT.601 YCbCr")?;
            request.set(middle, encoding, bt601);
            let (range, full) = choice(&middle_named, "COLOR_RANGE", "YCbCr full range")?;
            request.set(middle, range, full);
        }
        lay(&mut request, top, &top_named, slide_fb, crtc_id, size, size);
        request.set(top, id_of(&top_named, "zpos")?, 3);
        let (blend, premultiplied) = choice(&top_named, "pixel blend mode", "Pre-multiplied")?;
        request.set(top, blend, premultiplied);
        let tested = request.commit(&dev, AtomicCommitFlags::ALLOW_MODESET | AtomicCommitFlags::TEST_ONLY);
        println!(
            "test-only commit of {} planes at {}x{}@{}: {tested:?}",
            if two { 2 } else { 3 },
            size.0,
            size.1,
            mode.vrefresh()
        );
        request.commit(&dev, AtomicCommitFlags::ALLOW_MODESET)?;

        let bottom_fb = id_of(&bottom_named, "FB_ID")?;
        let (mut last, mut long, mut longest, mut refused, mut flips) =
            (None::<Duration>, 0u32, Duration::ZERO, 0u32, 0u32);
        for frame in 0..frames {
            let mut request = Request::default();
            request.set(bottom, bottom_fb, u64::from(below[frame as usize % 2]));
            if !two {
                // A dissolve of 24 steps, over and over.
                let step = u64::from(frame % 24);
                request.set(middle, middle_alpha, 0xffff - step * 0xffff / 23);
            }
            if let Err(e) = request.commit(&dev, AtomicCommitFlags::NONBLOCK | AtomicCommitFlags::PAGE_FLIP_EVENT) {
                refused += 1;
                if refused <= 3 {
                    println!("commit {frame} refused: {e}");
                }
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            'flip: loop {
                for event in dev.receive_events()? {
                    if let Event::PageFlip(flip) = event {
                        if let Some(before) = last {
                            let took = flip.duration.saturating_sub(before);
                            longest = longest.max(took);
                            long += u32::from(took > Duration::from_millis(25));
                        }
                        last = Some(flip.duration);
                        flips += 1;
                        break 'flip;
                    }
                }
            }
        }
        println!(
            "{flips} flips of {frames} commits; {refused} refused; {long} took over 25 ms; the longest {:.1} ms",
            longest.as_secs_f64() * 1000.0
        );

        // Everything off again.
        let mut request = Request::default();
        request.set(connector.handle().into(), id_of(&connector_named, "CRTC_ID")?, 0);
        request.set(crtc_id, id_of(&crtc_named, "MODE_ID")?, 0);
        request.set(crtc_id, id_of(&crtc_named, "ACTIVE")?, 0);
        for (plane, named) in [(bottom, &bottom_named), (middle, &middle_named), (top, &top_named)] {
            request.set(plane, id_of(named, "FB_ID")?, 0);
            request.set(plane, id_of(named, "CRTC_ID")?, 0);
        }
        let _ = request.commit(&dev, AtomicCommitFlags::ALLOW_MODESET);
        Ok(())
    }
}
