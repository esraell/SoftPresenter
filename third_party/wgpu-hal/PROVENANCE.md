# Where this copy of wgpu-hal comes from, and what was changed

This folder is the `wgpu-hal` crate, version 30.0.2, as published on crates.io
(<https://crates.io/crates/wgpu-hal/30.0.2>, SHA-256 of the published file
`a57452fe453658e141aafdb09de1028afa498805fab518238ddf372a518813ff`), from
<https://github.com/gfx-rs/wgpu>, where it lives in `wgpu-hal`. It is the layer of wgpu, the
graphics library SoftPresenter draws through, that speaks to each system's graphics (Metal on
a Mac, Vulkan, DirectX 12, OpenGL).

wgpu-hal is copyright the gfx-rs developers and licensed under MIT OR Apache-2.0; both licences
are here as `LICENSE.MIT` and `LICENSE.APACHE`, unchanged. SoftPresenter's changes are offered
under the same two licences, so they can go back to wgpu.

The workspace's `Cargo.toml` puts this copy in place of the published crate with
`[patch.crates-io]`. Its dependencies are the published ones, at the versions the app already
had, but for `naga`, which is the copy in `third_party/naga`.

## Why

`third_party/naga/PROVENANCE.md` has the account: the compiler of Intel's older Mac graphics
aborts on a compute shader that carries `max_total_threads_per_threadgroup`, so on an Intel
Iris 5100 with macOS 11.6 no graphics device could be made and SoftPresenter did not start.
This layer decides how shaders are written for a device, so the other half of the change is
here.

## What was changed

Marked `SoftPresenter:` in the source: in the Metal layer (`src/metal`), for the reason above,
in the OpenGL layer (`src/gles`), in the queue an Intel Mac's windows are shown through, and in how long a window's next picture is waited for,
each under its own heading below. Removed from the published
crate: `Cargo.lock`, `Cargo.toml.orig` and `.cargo-ok`. One file of the published
crate has Windows line endings (`src/vulkan/descriptor.rs`); git keeps it with Unix ones, as the
repository's settings say, and it is otherwise unchanged.

- **`mod.rs`, `adapter.rs`:** `PrivateDisabilities` has a new field,
  `broken_workgroup_size_attribute`, true for every Metal device whose name starts with
  "Intel" (the test upstream's other Intel workarounds use). It is not found out by trying the
  compiler, which upstream's proposed fix (pull request 10731) does at every start: the owner
  chose, on 2026-11-28, that every Mac with Intel's own graphics builds its compute shaders
  this way. Only the Iris 5100 below was tried. For the others it is an expectation that
  nothing is lost: the two ways of saying the number are meant to be the same to Metal, and
  until April 2026 (before wgpu's pull request 9327) wgpu said it in neither way, on any
  Mac.
- **`device.rs`:**
  - For such a device, shaders are written without the attribute (naga's
    `emit_workgroup_size_attribute`).
  - Its compute pipelines are given the workgroup's size as
    `MTLComputePipelineDescriptor.maxTotalThreadsPerThreadgroup` instead (macOS 10.14 and
    later, as the attribute is).
  - A pipeline Metal then makes with room for fewer threads than its shader's workgroup has
    is refused with an error that says both numbers, where its dispatches would otherwise do
    nothing and say nothing.

Shaders handed over as Metal text or a Metal library (wgpu's "passthrough") are left as they
are. Every other device, Apple's GPUs and AMD's included, is sent what the published crate
sends. The crate has `unsafe` code of its own throughout (calls into the systems' graphics);
the changes add none.

## The OpenGL layer

- **`src/gles/wgl.rs`, Windows' OpenGL:** a thread waits up to 6 seconds for the adapter's one
  context (`CONTEXT_LOCK_TIMEOUT_SECS`), as the EGL layer of the same crate waits (`egl.rs`,
  raised from 1 to 6 in wgpu's pull request 8692 for slow Android devices), where the
  published crate waits 1 second here and then panics, taking the wait for a deadlock. Every
  thread that draws shares the context, and holding it longer is ordinary work: a pipeline's
  shader translated, compiled and linked (`Device::create_compute_pipeline` holds it
  throughout), or `Device::wait` waiting for the GPU in `client_wait_sync` for up to
  `i32::MAX` nanoseconds (about 2.1 s), which wgpu-core does before each set-up of a
  window's surface. On 18 December 2026 a PC with an Intel HD Graphics 5500 (driver
  20.19.15.5063) on Windows 10, which draws only through OpenGL, crashed as it started: the
  screens' thread and the window's each make a painter then, and one waited over a second
  while the other's shader compiled. It panicked, panicked again while unwinding (the
  pipelines already made, let go, wait for the context too) and the program aborted. A longer
  wait still ends in a panic if the context is never let go: a deadlock is still reported,
  only later. wgpu's issue 5299 is the same panic; wgpu's trunk still waited 1 second here on
  18 December 2026. The 6 s are a margin, not a bound (a compile, or a drawing handed in, holds
  the context as long as the driver takes), so SoftPresenter also makes its painters one after
  the other where it draws through OpenGL: the screens' first, then the window's, before the
  screens draw anything, each thread waiting up to 60 s for the other's
  (`one_painter_at_a_time` in `crates/sp-app/src/output.rs`).
- **`src/gles/wgl.rs` and `src/gles/mod.rs`, long waits told:** the lock both
  `AdapterContext::lock` and `lock_with_dc` take is one function (`locked`), which first only
  tries the lock and reads the clock only when another thread holds the context. A wait longer
  than a second is told to the function SoftPresenter hands `tell_long_context_waits` (exported
  from `gles` on Windows), with its length, the waiting thread's name and where the context was
  asked for (`#[track_caller]`, as the panic's place is), so a computer's log shows how near it
  came to the 6 s. SoftPresenter writes each wait in the log as it is, and as a problem with
  only the thread and a range, over 1, 3 or 5 s, at most once a minute for each
  (`long_context_wait` in `crates/sp-app/src/main.rs`). The function is called with the
  context held, so the waiting thread's log line holds it a little longer. Nothing is told before it is asked, and a wait of a second or
  less costs nothing more than the published crate's.
- **`src/gles` (`wgl.rs`, `egl.rs`, `web.rs`, `mod.rs`, `device.rs`), nothing let go while a
  thread unwinds panics again:** what deletes a pipeline, buffer, texture, sampler, query set,
  fence, surface set-up, device or queue takes the context with `AdapterContext::lock_to_destroy`.
  On a thread that isn't unwinding it is `lock`, as in the published crate. On one that is, a
  second panic would abort the program (the crash of 18 December 2026 above), so it waits up to
  6 s, and after one wait in vain only tries, and gives up without a panic: what was to be
  deleted stays until the context goes, and a pipeline's program stays in the cache. Letting go
  of the context doesn't panic then either. Not covered: `Queue::wait_for_idle` and `Device::wait`,
  which wgpu-core calls as its queue is let go, at the end of the program.
- **`src/gles/device.rs`, a testing aid:** `SOFTPRESENTER_SLOW_GL_PIPELINES=<ms>` (or
  `<ms>:<times>`, either with `@<thread>`) has every compute pipeline of the painters made
  through OpenGL (or only the first that many; only those made on the thread named, with one;
  never the crate's own, labelled `(wgpu internal)`, unless `WGPU_DISCARD_HAL_LABELS` takes the
  labels away) take that many milliseconds longer, the adapter's one context held all the
  while, as a driver slow to compile a shader does, and says each hold on the standard error,
  as it does a value not of that form. It is honoured only in a test copy of SoftPresenter (one
  with `SOFTPRESENTER_DATA` set), read once, and does nothing otherwise. SoftPresenter's
  end-to-end tests of a slow OpenGL driver use it (`crates/sp-app/tests/e2e.rs`). It goes with
  this copy.

## The wait for a window's next picture

- **`src/patience.rs` (new), `src/dx12/mod.rs`, `src/vulkan/swapchain/native.rs`:** wgpu-core
  gives every surface a second to come with its next picture, and nothing above it can say less.
  SoftPresenter's window is drawn on the thread that takes the keys, so each late picture kept
  them, and with them the change of the audience's screens, for up to that second. A thread can
  now say how long it can wait (`patience::with`), for its own askings only. Vulkan then waits
  that long for its two waits together, and its "not ready", said when it was not to wait at all,
  is a wait that ran out and not a surface to set up again. DirectX 12, whose published layer
  goes on with the next picture when its wait runs out, gives up instead unless told to go on.
  Either way nothing has been taken when the wait runs out, and the surface can be asked again.
  On Windows the Vulkan layer takes the picture first and then waits for its fence. When that
  wait ran out, the published crate called it an unexpected error, after which wgpu-core counts
  the whole graphics device as lost: one picture over a second late ended all drawing, in every
  window. Now the picture taken is kept, the asking ends with a timeout, and the next one waits
  for the same picture. This holds for every thread. It is wgpu's issue 9029
  (<https://github.com/gfx-rs/wgpu/issues/9029>), mended in its pull request 11000
  (<https://github.com/gfx-rs/wgpu/pull/11000>, merged on 6 December 2026, in no release on
  23 December: 31.0.1 is older).
- **`src/vulkan/instance.rs`, `src/vulkan/swapchain/mod.rs`, `src/vulkan/swapchain/native.rs`:**
  such a picture has its fence, its semaphore and its swapchain in use by the window system, and
  Vulkan allows none of them to be destroyed then; the published crate destroyed them (after the
  device was lost, as above). A surface set up again meanwhile now looks for the fence for 50 ms at
  most (`picture_came`), and otherwise answers with a timeout and changes nothing: SoftPresenter
  sets it up again a little later. A surface let go for good waits a second, and if the picture
  still hasn't come, leaves the swapchain, what belongs to it, the surface and the device
  undestroyed until the program ends, and says so (`patience::tell_left_behind`, which
  SoftPresenter writes in its log). A lost device has nothing in use, so all of it goes then.
  What a wait for the picture came to is judged by two small functions, `taken` and `let_go`, which
  have tests.
- Otherwise a thread that says nothing waits as with the published crate, but that DirectX 12 and
  Vulkan look at one thread-local value. OpenGL doesn't wait here, but as a picture is shown, and
  is left as it was.
- **A testing aid:** `patience::next_picture_late` has the next picture a thread takes through
  Vulkan on Windows or DirectX 12 be ready so much later, for SoftPresenter's
  `SOFTPRESENTER_LATE_FENCE`. It only sleeps; nothing else calls it.

## The queue a window's pictures are shown through (Metal, Intel Macs)

- **`src/metal/shown_through.rs` (new), `mod.rs`, `surface.rs`:** in a build for Intel Macs each
  surface shows its pictures through a queue of its own. The published crate shows them through
  the queue all drawing goes to. The order is kept by the graphics, with an event the drawing's
  queue signals and the surface's waits for; no thread waits. The queue goes with the surface, and
  is made anew for another device. When no queue or event can be had, the picture is shown as in
  the published crate, as it is on every other computer. The change adds no `unsafe`.

  Why: on an iMac of 2015 (Radeon R9 M395, macOS 12.7.6) a picture shown by itself, a second or so
  from the ones around it, could leave the drawing's queue standing. By Metal's own times, what the
  screens handed over next was taken on by the system up to 1.1 s later and then took 2.5 ms, while
  small pieces of work on another queue were taken on at once. Measured on 24 December 2026, with
  two displays, a slide changed 60 to 160 ms after such a picture, and late meaning 300 ms or more
  from the key to the slide: with the operator's window drawn and shown once a second, 13 of 38 late;
  drawn and not shown, 0 of 52; only cleared and shown, 12 of 30; shown through a queue of its
  own, 0 of 51 (this one by a test build's first form of the change, for that window alone).

  As it is here, on the same iMac on 25 December 2026, for every window: no late slide, and of a film
  of 60 pictures a second 41 of 46,121 were not shown, against 1,363 of 46,082 without it (45 plays
  each, by turns). It takes 4 to 10 hundredths more of one processor core while a film plays in most
  arrangements. A dissolve over a film then draws up to 113 pictures a second on a 60 Hz display,
  where the standing queue had held it to 62; with no film it draws about 150 with the change or
  without.

  The tests in `shown_through.rs` are not run with the workspace's, as this crate is not in it:
  `scripts/wgpu-hal-tests.sh` runs them on a Mac, as the checks on GitHub do.

## A testing aid: the device removed (DirectX 12)

- `src/dx12/mod.rs`: `remove_device_at_next_submit` has the next submission ask the system to
  remove the device (`ID3D12Device5::RemoveDevice`), for the app's `SOFTPRESENTER_LOSE_GPU`.
  Nothing else calls it, and it is only in a build with the feature `remove-device`, which no
  released build has.

## Checked

That a wait that ran out is no lost device has a test, `a_late_picture_is_not_a_lost_device`.
The workspace's own test run leaves it out, as this crate is no member. From the repository's
folder, with a build folder of its own (it writes a `Cargo.lock` here, which is not kept):

    cargo test --manifest-path third_party/wgpu-hal/Cargo.toml --target-dir target/wgpu-hal --lib --features vulkan a_late_picture

On the Mac mini of 2014 (Intel Iris 5100, macOS 11.6, build 20G165): the device is made, every compute
pipeline the app builds is accepted (wgpu's own, Vello's last stage with a workgroup of 64,
SoftPresenter's two with 64), and no crash report of the compiler is left. `CHANGELOG.md` and
the commit say what was drawn with them.

The OpenGL changes, on the conference PC (Intel UHD 770, Windows 11, OpenGL asked for with
`WGPU_BACKEND=gl`, a slow driver played by the testing aid), 18 December 2026: with the wait at
1 s and holds of 1.5 s, the start panicked (`Could not lock adapter context`) and ended; with
6 s it answered. With the painters made one after the other and holds of 7 s,
`a_slow_opengl_driver_holds_up_the_start_without_ending_it` passed, and the same start with
them made at once (`SOFTPRESENTER_PAINTERS_TOGETHER`) panicked after its 6 s wait and ended.
`opengl_painters_made_at_once_wait_for_each_other_and_the_log_says_how_long` passed, its log
with an event for each wait over a second (`The thread main waited 1.50 s for the OpenGL
context, asked for in device at line 726`) and a problem with its range (`… waited over 1 s …`).

With the hand-off one way only (the window waited for the screens' painter, and the screens then
drew at once) and the window's first pipeline held 7 s while a screen's window was said to be
uncovered every 500 ms, the screens' thread panicked after 6 s (`device.rs:1818`, the poll of
each pass) and started over. With it both ways,
`a_slow_opengl_driver_making_the_windows_painters_holds_up_no_screen` passed, and the three
tests passed twice in a row. With every pipeline of the painters held 1.5 s and the screens'
passes coming every 500 ms, each thread waited about 30 s for the other's painters and no
thread waited for the context. With the screens' first pipeline held 63 s, the window said at
each 5 s that it was waiting, went ahead at 60 s with the problem saying so, waited 3.0 s for
the context, and the start finished. A start with no testing aid waited 0.3 s each way. Not run
on an Intel HD Graphics 5500 itself.

## One call at a time on the queue (Vulkan)

- **`src/vulkan/mod.rs`, `adapter.rs`, `swapchain/native.rs`:** a lock of the device's own
  (`queue_order`) is held for each submit, each present, and each wait for the queue or the device
  to come idle, and for nothing else. Vulkan forbids any two of them at once on one queue. The
  published crate keeps submits and presents apart, but as a surface is set up or let go it waits
  for the device (`vkDeviceWaitIdle`) beside another thread's submit.

wgpu mended this in wgpu-core, by AdrianEddy with Claude Code
(<https://github.com/gfx-rs/wgpu/pull/10675>, merged as 64bd5d5ab974ff64efe504dfed1ac8771bc72693, in
31.0.0; MIT OR Apache-2.0, as this copy). Its author had the published code crash in 14 of 16 runs
on an NVIDIA RTX 5090 with Vulkan on Windows, one thread setting a surface up while another
submitted without a pause, and in none of 8 with the change. wgpu-core isn't copied here, so
the lock is here, and it isn't held while a swapchain is made or let go, as theirs is. Their figures
are for their change: this smaller one was not run on an NVIDIA card. The change adds no `unsafe`.
It goes with wgpu 31.0.0 or later.

## Waits for the queue to come idle (DirectX 12)

- **`src/dx12/mod.rs`, `device.rs`:** as a surface is set up or let go, the published crate has the
  queue signal a fence and waits for it. The value is the fence's own plus one, read and signalled
  with no lock, on one fence for all surfaces of a device. With three such waits at once the fence
  can be set back to a value it had passed, and the wait that asks only then to be told of the next
  one never ends. Now each wait has a value of its own, and they are asked for in order, under a
  lock held for that alone (`Idler::wait`). (What the published crate calls the present queue is
  the device's one queue, so this waits for all drawing handed over before it.)

- **The same, and `src/patience.rs`: the wait has a limit.** In the published crate it has none. On
  25 December 2026 SoftPresenter hung at quit in it, in 2 of 4 runs on Windows' software drawing (the
  operator window's surface let go; why the queue stood is not known). A surface set up waits 5 s, and
  then answers with a timeout with nothing changed: the window keeps its picture and is set up again
  later. One let go waits 15 s, and then its swapchain is left undestroyed until the program ends, as
  what the queue uses may not be destroyed. `tell_queue_at_work` says so to SoftPresenter, for its
  log. wgpu-core's own waits for the queue, as the device goes, still have no limit; SoftPresenter's
  limit on its whole quit stands over those. Tested by
  `a_wait_runs_out_while_the_queue_stands_and_ends_once_it_goes_on`, as below.

The numbers were read in the code, not met in use. wgpu's pull request 10675 (above) has a lock in wgpu-core around
the whole of it, for a milder outcome of the same numbers: a wait that ends too early. Tested by
`the_fence_never_goes_back_with_waits_at_once_on_several_threads`, on Windows only:

    cargo test --manifest-path third_party/wgpu-hal/Cargo.toml --target-dir target/wgpu-hal --lib --features dx12 idler_tests

It goes with wgpu 31.0.0 or later.

## A picture in hand when the device is lost (Vulkan)

- **`src/vulkan/swapchain/native.rs`:** a surface let go while one of its pictures is taken and not
  shown leaves that picture's semaphores undestroyed. The published crate panics ("still in use by
  a SurfaceTexture"). Once the device is lost, wgpu-core 30 neither shows nor takes back a picture
  (`present` and `discard` in its `present.rs` ask first whether the device is valid) and drops it
  only after the surface is let go, so an app that lets everything go to make another device met
  that panic whenever a drawing had a picture in hand.

This is the part in wgpu-hal of wgpu's own mend, by MarcelStruckWO
(<https://github.com/gfx-rs/wgpu/pull/10230>, merged as 3b3506ea31154edc04de64debda0e780cba2639c;
MIT OR Apache-2.0, as this copy). Its other part, in wgpu-core, lets the picture go first, so that
nothing is left behind; wgpu-core isn't copied here, so each window whose picture was in hand at a
loss leaves the few semaphores of that one picture. It goes with a wgpu that has the pull request.
Tested end to end by
`a_slide_comes_back_when_the_device_is_lost_with_a_screens_picture_in_hand` and the test after it.

## Updating

As for `third_party/naga`: when wgpu takes a fix for issue 5827, drop both copies, but only
once the wgpu taken waits at least as long for the OpenGL context on Windows (`wgl.rs`) and
can tell of a long wait, and has pull request 11000 (a late picture, above); or with
these changes carried over to it. The testing aid goes with the copy, and with it the end-to-end tests that use it; the app's call to
`tell_long_context_waits` goes too, or is moved to what wgpu gives instead.
