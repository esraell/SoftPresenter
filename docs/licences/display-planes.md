# Display planes: the `drm` crates

On a Linux box with no window system (SoftPresenter Room on a Raspberry Pi or an old PC, started
with `--screens-only` from the console), SoftPresenter shows its screens through the display
hardware's own planes: the kernel's mode-setting calls (KMS), made by `crates/sp-kms`. Those calls
go through the `drm` crate and the three crates it is made of. They are built for Linux only.

| Crate | Version | What it is | Copyright | Licence |
|---|---|---|---|---|
| `drm` | 0.15.0 | The safe binding to the kernel's display calls | Tyler Slabinski, Victoria Brekenfeld | MIT |
| `drm-ffi` | 0.9.1 | The calls themselves | Tyler Slabinski | MIT |
| `drm-sys` | 0.8.1 | The kernel's structures and numbers | Tyler Slabinski | MIT |
| `drm-fourcc` | 2.2.0 | The names of pixel formats | Daniel Franklin | MIT |

The first three are from <https://github.com/Smithay/drm-rs>, the fourth from
<https://github.com/danielzfranklin/drm-fourcc-rs>. The MIT licence can be combined with the GNU
GPL version 3. They ship unchanged as part of the app on Linux, among the libraries
[NOTICE.md](../../NOTICE.md) speaks of under "Other libraries".

## What comes with them

`drm-sys` needs `linux-raw-sys` 0.9 (<https://github.com/sunfishcode/linux-raw-sys>, by Dan Gohman;
Apache-2.0 with the LLVM exception, Apache-2.0 or MIT, at the user's choice): the kernel's
constants and structure layouts, with no code that runs. Other versions of the same crate were in
the app already, brought by `rustix`. Everything else the four crates use (`bitflags`, `bytemuck`,
`libc`, `rustix`) the app used before.

## What is not used

No library of the system's is linked: not `libdrm`, `libgbm`, `libudev`, `libinput` or `libseat`.
The crates make the kernel's calls themselves. A display plugged in or out is heard from the
kernel directly, through `nix`, which the app used before.
