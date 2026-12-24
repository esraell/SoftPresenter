# Live values: what the window and the phone page need

This is for whoever draws the live values in the operator's window and on the phone page. The
app side is done: the values, setting them, lists, fields in a box's words, saving, and the
commands (`sp value …`, [the command line guide](cli.md#live-values)). There is no window for
any of it yet.

## A box that shows live values

A text box shows live values when it is linked to **Live values** (`TextLink::Fields`) and its
words have fields in braces: `Raised {fundraiser.raised:money} of {fundraiser.goal:money}`. The
box's own words are the template. Its styled runs (bold, colour, size) are kept around each
field, so one part can be bold and the number beside it plain.

- In the slide, prop, theme and stage editors, the Linked Text menu needs a **Live values**
  entry. Choosing it keeps the box's words as they are; it doesn't replace them with a stand-in.
- While editing, the box shows its words with the braces, so the fields can be typed and
  changed. A way to put a field in without typing it would help: a list of the values and their
  parts (`fundraiser` › `raised`), and the formats (`money`, `thousands`, `decimals=N`,
  `prefix=`, `suffix=`).
- On the screens and in the previews, each field shows what its value holds now.
- A field names its value by name. Renaming a value doesn't change the fields; the window could
  offer to change them in every box when a value is renamed.

## The list of values

One row for each value, as `sp values --json` gives it: the name, the kind (text, number,
picture, record, list), what it shows now (a list: "item 2 of 5"), when it was set, and whether
it is stale. From there:

- **Add** and **edit**: the name and kind, and for numbers the decimals, grouping, prefix and
  suffix; how long it stays fresh and what it shows when it isn't (keep it, show nothing, or
  words of your own); for records and lists, which fields hold pictures; for lists, how often it
  moves on by itself.
- **Set by hand**: a field for a text or a number. A record or a list is set from outside as
  JSON; a small table of its fields or items would let the operator fix one by hand
  (`value set needs.2.text …`).
- **A list's buttons**: Previous, Next, and the item number, as the phone page has them.
- **Remove**, which Undo puts back.

## Objects that follow values

Commands set these today (`sp slide link`, [the command line guide](cli.md#changing-a-slide));
the editors need them too. Each is kept on the object as `value_links` (a build from before
them leaves it unread and shows the object as the editor made it).

- **Picture**: a picture object shows a picture value (`testimonial.photo`) in place of its own
  file, in its own place and mask (a round photo). While there is no picture (still coming, or
  it can't be had) the object isn't drawn. In the inspector: a "Show a live value" choice under
  the picture, with the values and parts that hold pictures.
- **Fill**: a shape is drawn to a share of its width, from its left (its right when flipped):
  one number from 0 to 1, or one part out of another (`fundraiser.raised / fundraiser.goal`). At
  0 it isn't drawn. In the inspector: "Fill from a live value", two pickers (the amount, and
  out of what), and a preview of the share now.
- **Show when**: any object shows only while a part of a value holds something (not empty, and
  not `false`, `0`, `no` or `off`). In the inspector: a "Show only when" picker, for every kind
  of object, in every editor (the same settings everywhere).
- In the editors, an object that follows values could show what it shows now, with a mark that
  it follows a value, and a hidden one ghosted rather than gone, so it can still be picked.
- A value with a picture changes as a whole: while its new picture is coming, the screens keep
  the last of it, words and picture. Nothing for the window to do; worth saying in its help.

## Sources

Commands set these today (`sp source …`, [Live values: sources](live-values-sources.md)). For
the window, at the computer only (the phone page and Stream Deck see the list, never change it):

- A list of sources, one row each: the name, the kind (fetch, stream, WebSocket, file), how it
  is doing (live; trying again in N s, with why; paused) and when its values last changed, as
  `status --json`'s `sources` gives them. A source whose values couldn't be set (`set_error`)
  says why in words.
- **Add** and **edit**: the name, kind, address (a file chosen with the file window), format,
  how often, headers (a secret one typed into a password field, never shown again), and the
  rules, each "this part of what it sends → this value", with **Test** showing what each rule
  would set before it is saved.
- **Pause**, **Resume** and **Remove** on each row.

## On the phone page

The page has the `values` part (see [the Remote Control API](remote-api.md)). Control and
Buttons pages may set values and move lists, but not add, edit or remove them. For a list: its
current item, "item 2 of 5", and Previous and Next. For a text or number: a field to type in and
Set. A picture field shows its web address or file name. The page can list the sources and how
each is doing (`sources`), never add or change one.
