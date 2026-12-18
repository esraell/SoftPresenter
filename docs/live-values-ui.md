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

## On the phone page

The page has the `values` part (see [the Remote Control API](remote-api.md)). Control and
Buttons pages may set values and move lists, but not add, edit or remove them. For a list: its
current item, "item 2 of 5", and Previous and Next. For a text or number: a field to type in and
Set. Pictures aren't fetched yet (branch `graphics/pictures`), so a picture field shows its web
address or file name for now.
