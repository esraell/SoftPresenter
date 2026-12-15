# Inter and JetBrains Mono: the typefaces the window is set in

SoftPresenter's own window (its lists, keys, clocks and settings) is set in two typefaces built
into the program, in [`crates/sp-app/fonts`](../../crates/sp-app/fonts). Windows, Linux and the
Mac all draw the same letters, as wide and as high in a key, with nothing to install. Slides are
not set in them: those use [SoftPresenter Sans](softpresenter-sans.md) or the typeface a theme
names. The Bible page's book typeface is still the computer's own.

| Typeface | Used for | File | Version | From |
|---|---|---|---|---|
| Inter | Ordinary words | `InterVariable.ttf` | 4.1 (the file names itself "Version 4.001") | `Inter-4.1.zip`, release v4.1 of <https://github.com/rsms/inter> |
| JetBrains Mono | Numbers, clocks, key labels, small capital headings | `JetBrainsMono[wght].ttf` | 2.304 | `JetBrainsMono-2.304.zip` (`fonts/variable/`), release v2.304 of <https://github.com/JetBrains/JetBrainsMono> |

Both files are as their projects released them, unchanged. Each holds every weight; the program
draws each at the weights its design gives. Both have Latin and Cyrillic letters. A letter
neither has is drawn from the computer's own interface font (Segoe UI on Windows, DejaVu Sans on
Linux) or from Arial Unicode where the computer has it, so a Bible's name in Hebrew or Arabic
still shows. A script none of those has on that computer (Chinese on most Windows and Linux
computers) is not drawn, as before.

SHA-256 of the files:

- `InterVariable.ttf`: `4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf`
- `JetBrainsMono[wght].ttf`: `662a196d58f1183bf2d77428b6d5283fe3f45161ab021bea4036bc98e5cac016`

## On the Remote Control page

The phone page is set in the same two faces. Remote Control serves their web files, from the
same two releases and unchanged, in
[`crates/sp-app/src/remote/page/fonts`](../../crates/sp-app/src/remote/page/fonts):
`InterVariable.woff2` (the release's `web/InterVariable.woff2`) and `JetBrainsMono-Regular`,
`-Medium`, `-Bold` and `-ExtraBold.woff2` (its `fonts/webfonts/`). The page's address
`/fonts/Inter-LICENSE.txt` and `/fonts/JetBrainsMono-OFL.txt` serve the licences beside the
window's own files. SHA-256:

- `InterVariable.woff2`: `693b77d4f32ee9b8bfc995589b5fad5e99adf2832738661f5402f9978429a8e3`
- `JetBrainsMono-Regular.woff2`: `a9cb1cd82332b23a47e3a1239d25d13c86d16c4220695e34b243effa999f45f2`
- `JetBrainsMono-Medium.woff2`: `086c48dfbea9ddaff1320f7e09399b8e2924e88ce67453721255db3bdbb5a353`
- `JetBrainsMono-Bold.woff2`: `c503cc5ec5f8b2c7666b7ecda1adf44bd45f2e6579b2eba0fc292150416588a2`
- `JetBrainsMono-ExtraBold.woff2`: `88097a36a292c145a14394f1fd5133f76b9a3d6fdb133834b2c94a3db61dd39a`

## The licence

Inter is copyright 2016 the Inter Project Authors. JetBrains Mono is copyright 2020 the JetBrains
Mono Project Authors. Both are licensed under the SIL Open Font License 1.1, which allows a font
to be used, changed and shared, alone or bundled with software, and can be combined with the GNU
GPL version 3.

The licence asks three things, which are done here:

- **The notices stay.** [`Inter-LICENSE.txt`](../../crates/sp-app/fonts/Inter-LICENSE.txt),
  [`JetBrainsMono-OFL.txt`](../../crates/sp-app/fonts/JetBrainsMono-OFL.txt) (each the licence
  with its copyright line, as its release carries it) and
  [`JetBrainsMono-AUTHORS.txt`](../../crates/sp-app/fonts/JetBrainsMono-AUTHORS.txt) sit beside
  the font files. The Mac app carries them in `Contents/Resources/InterfaceFonts`, the Windows
  package in its `Licences` folder and the Linux package in `/usr/share/doc/softpresenter`.
- **The names stay with unchanged files.** Neither licence reserves a font name, and the files
  are not changed, so they keep their names.
- **They stay under the OFL.** The font files are not relicensed; the rest of SoftPresenter is
  under the GNU GPL.

[NOTICE.md](../../NOTICE.md) names them.
