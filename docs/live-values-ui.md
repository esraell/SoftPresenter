# Live values in the editors, Settings and the phone remote

## Choosing a value for a box

The Linked Text menus in the slide, prop, theme and stage layout editors can offer the
definitions in `HomeState::live_values.entries` by name. Store the choice as
`TextLink::Value { id }` using the definition's UUID. `links::placeholder` uses that UUID to
show the current name in brackets. Reuse the same choice when changing the link on an existing
box. A rename keeps the link. Removing a live value leaves the link in place, with empty text on
the screens. Undo restores the UUID and makes those boxes work again.

The usual text styles and box placement apply. The text on the screens comes from the reading
and the definition each time it changes. On a stage layout, use an ordinary linked text box for a
live value. The words now and next can also include live values from their slides.

## Keeping the list

The computer can show the name, kind, last reading, set time and stale state from the entries.
The definition holds the decimal places, grouping, prefix and suffix, the age in seconds at
which the reading becomes stale, and whether to keep it, hide it or show other text. The
reading holds the text as entered and its set time. Use the raw reading in the typing field
and the formatted reading for display. The same operations are available as `sp value add`,
`edit`, `set`, `clear` and `remove`, with their validation and saving. See
[the command line guide](cli.md#live-values).

## Typing from a phone

Use the snapshot and updates to the `values` part. Each row supplies `name`, `kind`, `shown`
and `stale`. Use `shown` as display text. Give numbers a typing field that accepts a decimal
point and text a field that allows line breaks. Send the entered string in
`["value","set",NAME,VALUE]`, or send `["value","clear",NAME]` to empty it. Follow later
`values` changes for the displayed result. The Control and Buttons roles both have these
commands. The protocol and its pacing are in the [Remote Control API](remote-api.md#the-state-part-by-part).
