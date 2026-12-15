# The room's waiting screen: the QR code's library

A working note, not legal advice.

A copy that runs its screens only (SoftPresenter Room) shows the address a phone opens to join
the room as a QR code on the room's TV (`crates/sp-app/src/room_screen.rs`). The code's modules
are worked out by one crate, which brings no other crate with it; SoftPresenter draws them
itself.

| Crate | What for | Licence |
|---|---|---|
| [qrcodegen](https://crates.io/crates/qrcodegen) 1.8 | the modules of a QR code for a text, at a chosen error-correction level | MIT |

qrcodegen is Project Nayuki's QR Code generator library, copyright Project Nayuki. The MIT
licence asks that its copyright notice and permission notice go with copies of the library; it
can be combined with the GNU GPL version 3.

"QR Code" is a registered trademark of DENSO WAVE INCORPORATED.
