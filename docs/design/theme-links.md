# Theme Editor: what each box holds

A template's text boxes are linked to a slide's words by the box's role, never by its name. This
page says how the Theme Editor shows that link and keeps it from breaking unseen.

## 1. A tag on every text box

In the Theme Editor (usual templates and a version's), each text box has a small grey tag inside
its top left corner: the round label the playlist uses after an item's name (dark card, dim small
capitals-weight words). It says what the box holds: **Main**, **Translation**, **Reference**,
**Translation reference**, a kind of the template's own by its name (**Ru verse**,
**Main (own box)**), or **Fixed text**. It is painted over the canvas by the window, so it is
never on a screen or in a thumbnail, and it takes no clicks.

## 2. What a new box holds

- A new text box (the T key, Add Text, a paste, Duplicate, a drop) holds the first free of
  **Main**, then **Translation**; on a Bible template **Main**, then **Reference**.
- When those are taken it is **Fixed text**: words typed into the template itself
  (double-click the box), the same on every slide. In the file it is a text object among the
  template's shapes and pictures, so old files read as before and nothing new is saved for
  templates without one.
- A pasted or duplicated box keeps its kind when the template has no box of that kind.
- No kind is ever made from a box's name. A kind of the template's own is made on purpose:
  the inspector's **Holds** menu ends with **Fixed text** and **New kind of words…** (a name
  field and **Add**). The Bible page's boxes for each translation are untouched.

## 3. One plain line under the canvas

Between the canvas and the status line, a line that is always there in the Theme Editor (empty
when there is nothing to say), with one key at its right end:

- `No Main box: songs shown with this template won't show their main words.` — **Add a Main Box**;
  or, where a box of the template's own is called as the Main box is (a theme saved before):
  **Make “Main (own box)” the Main Box**
- When the usual look still puts the main words in another box (never in a version):
  `No Main box: songs’ main words go in “{box}”. A version would leave them out.` — **Make It Main**
- In a version: `This version leaves out {Translation}, which the usual template shows.` —
  **Add a Box**
- With Real song on and a song whose slides another template draws:
  `“{song}” is drawn with the template “{template}”, not this one.` (no key)

The first two have the amber dot the app uses for things to take care of; the others are in dim
grey. One line shows at a time, the main words first. Each is worked out by the functions the
screens draw with, not from the boxes' names. The inspector's Not shown with this template rows
stay as they are.

## 4. The preview is the screen

At the right of the status line, before the backdrop and Grid: the key **Real song** and, after
it, a menu with the song's name (greyed while Real song is off; a fixed width, a long title cut
short; a search field and the songs, as where a placeholder is filled). In a window too narrow
for both and the X Y W H numbers, the menu is narrower and the numbers are cut at their end. On, the
canvas shows a slide of that song drawn by the function the audience screens draw with, in the
version whose templates are open. The boxes' outlines and tags stay, and the template can still
be changed, so a box with no words in it is seen at once, with the line from 3. The song is the
one open, or else the first with a translation; the slide is its first that this template draws,
one with a translation if there is one. A Bible template has no real song: both are greyed and
say why.
