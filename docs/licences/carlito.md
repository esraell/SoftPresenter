# Carlito: the typeface that stands in for Calibri and Calibri Light

Most PowerPoint files name Calibri and Calibri Light, which come with Microsoft's programs and may
not be passed on with others. Where a slide names one of them and the computer hasn't got it,
SoftPresenter sets the words in Carlito, whose letters are made to be as wide as Calibri's, so the
lines break in the same places. Carlito is built into the program, four files (Regular, Bold, Italic
and Bold Italic) in [`crates/sp-render/fonts`](../../crates/sp-render/fonts). It has Latin, Cyrillic
and Greek letters.

The files are version 1.104, unchanged, from `ofl/carlito` of <https://github.com/google/fonts> at
commit `605c9f29dd5770762bd7ee8ea8ac4ae7664b2b7b`, which had them from
<https://github.com/googlefonts/carlito>. SHA-256:

- `Carlito-Regular.ttf`: `f6418f708baede9789daef5d458c0f53d2a888af9820e8062934e504fedc6595`
- `Carlito-Bold.ttf`: `bb5d20f79b82599ec72983597437373a80f2d2085fa91fc144fd74e876a594db`
- `Carlito-Italic.ttf`: `0b019225e58d702bfedcbd35c21696769f8ee115cb6343f84c2f240312450d1c`
- `Carlito-BoldItalic.ttf`: `b32928186c119599e03ca6a1ffc680fdcb7fac95772f4b95d989cf6cd3861517`

## The licence

Carlito is copyright 2013 the Carlito Project Authors, designed by Łukasz Dziedzic. It is licensed
under the SIL Open Font License 1.1, which allows the font to be used, changed and shared, alone or
bundled with software, and can be combined with the GNU GPL version 3.

The licence asks three things, which are done here:

- **The notices stay.** [`Carlito-OFL.txt`](../../crates/sp-render/fonts/Carlito-OFL.txt) (the
  licence, with the copyright line, as the project has it) sits beside the font files. The Mac app
  carries it in `Contents/Resources/Carlito`, the Windows package in its `Licences` folder and the
  Linux package in `/usr/share/doc/softpresenter`.
- **The name stays with unchanged files.** "Carlito" is a Reserved Font Name, so a changed file may
  not have it. Leaving letters out to make a file smaller, or packing it in another format, is a
  change too: the files go into the program as they are.
- **It stays under the OFL.** The font files are not relicensed; the rest of SoftPresenter is
  under the GNU GPL.

[NOTICE.md](../../NOTICE.md) names it.

## How it is used

`stand_in_for_calibri` in `crates/sp-render/src/fonts.rs` is the one place that decides: when the
computer's fonts have been found and Calibri isn't among them, Carlito answers to that name in the
collection all slide text is laid out from. The same holds for Calibri Light by itself: its words
come out heavier than in the real one, since Carlito has no light letters, and its bold is Carlito's
bold. (Windows counts Calibri Light among the weights of Calibri and knows no typeface of that name,
so words in it are set in Carlito there even where the font file is installed.) Everything else stays
as it was: a Calibri, or a Calibri Light known by that name, is used where the computer has it, and
every other missing typeface is replaced as before. Slides keep the typeface's name, the app goes on
saying that it isn't on the computer, and Carlito is not in the font list.
