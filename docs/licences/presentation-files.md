# Presentation files (.pptx)

SoftPresenter reads a `.pptx` file directly into slides (`crates/sp-app/src/pptx.rs`). The file
is a zip of XML parts. The format is public (ECMA-376, Office Open XML), and no program is needed.

Two things are taken from another program's code. One is the list of the ids PowerPoint's built-in table
styles have (`crates/sp-app/src/pptx/table_styles.rs`, which keeps the notice). It is from
LibreOffice, `oox/source/drawingml/table/predefined-table-styles.cxx` at commit 24b34dde1, under
the Mozilla Public License 2.0 (<https://mozilla.org/MPL/2.0/>), which may be used in a program
under the GPL. What each style looks like is written from the styles PowerPoint puts into its files.

The other is part of the table of the forms a shape has by name
(`crates/sp-app/src/pptx_outline/forms.txt`, which keeps the notices and says of what isn't from
there where it is from): which points most forms have, in which order, and where their words stand.
It is from LibreOffice, `svx/source/customshapes/EnhancedCustomShapeGeometry.cxx` at the same
commit, under the Mozilla Public License 2.0; that file incorporates work of the Apache Software
Foundation under the Apache License 2.0 (<http://www.apache.org/licenses/LICENSE-2.0>).

Where the standard doesn't say how large an arrowhead is, the numbers were learned from LibreOffice
(`oox/source/drawingml/lineproperties.cxx`, MPL 2.0); its code isn't copied.

| Crate | Licence |
|---|---|
| roxmltree 0.21 (std only) | MIT OR Apache-2.0 |
| zip 9 (deflate only) | MIT |

Both were already in the build (roxmltree through the font and picture libraries); reading
presentations adds no new crate, only a direct use of them.

## What is not trusted

A `.pptx` may come from anyone.

- The zip is read through `sp_model::bounded_zip`, the same code that reads zipped Bibles:
  the zip's size, the number of entries, each entry's unpacked size and all of them together
  are bounded by what is actually read, never by what an entry says about itself; a zip whose
  entries overlap is refused; an entry's name is a key into a table and never a place on
  disk; a zip inside a zip is not opened.
- XML is read by roxmltree with document type declarations refused, so an entity is never
  expanded and nothing a file names is fetched; nesting deeper than 64 elements or more than 64
  attributes on one element refuses the part.
- A picture over 32 MB, or with more than 64 million pixels, is left out and its slide is named
  in the import's notice; a picture is only copied into the Images folder under a name the app
  makes.
