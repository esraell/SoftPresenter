# Example: a fundraiser and prayer needs, fed live

Two lower thirds that follow live values, fed by a file another program writes:

- **Fundraiser** (slide 1): the total raised out of the goal, a progress bar that fills to
  match, how far there in percent, and a testimonial with a round photo, a name and a few words.
- **Prayer needs** (slide 2): one need at a time, the next every 8 seconds.

| File | What it is |
|---|---|
| `Fundraiser.sppres` | The song with the two lower thirds. |
| `feed.json` | The data, as a fundraiser's server would send it. |
| `change-feed.sh` | Changes `feed.json` every few seconds: the total goes up and the testimonial changes. |
| `photos/` | Stand-in portraits for the testimonials: `ann.png`, `ben.png`, `cara.png`. |

## Run it

Make the values the slides show, once, at the computer:

```sh
sp value add fundraiser kind=record prefix=$
sp value add testimonial kind=record pictures=photo
sp value add needs kind=list every=8
```

Copy this folder somewhere of your own, put its photos in the `Images` folder of
SoftPresenter's data folder, and add a source that reads its feed. Each `--map` sets one value
from one part of the document:

```sh
cp -R docs/examples/fundraiser ~/fundraiser-demo
mkdir -p ~/Documents/SoftPresenter/Images
cp ~/fundraiser-demo/photos/*.png ~/Documents/SoftPresenter/Images/
sp source add feed file ~/fundraiser-demo/feed.json \
  --map fundraiser=fundraiser --map testimonial=testimonial --map needs=needs
sp source test feed
sp sources
```

`source test` says what each rule would set, and changes nothing. `sources` says how each source
is doing: `live`, or what is wrong.

Bring in the slides and put them on screen:

```sh
sp song import ~/fundraiser-demo/Fundraiser.sppres
sp go Fundraiser 1
sp go Fundraiser 2
```

Start the changes, and watch the screens follow. Stop it with Ctrl-C:

```sh
~/fundraiser-demo/change-feed.sh
```

`sp status --json` shows the values (`values`), each source's state (`sources`), and the slide's
words as the screens show them (`live.shown_words`).

## Photos

A testimonial's `photo` is the name of a picture in the `Images` folder of SoftPresenter's data
folder, or an `https://` address. The data folder is `~/Documents/SoftPresenter` on a Mac,
`%APPDATA%\SoftPresenter` on Windows and `~/.local/share/softpresenter` on Linux. Without the
picture, the testimonial shows its words only. A photo from a web address is fetched off the
screens' thread and kept, and never from this computer or its own network.
`status --json` names the pictures the slide on screen shows, as `live.shown_pictures`.

A record changes as a whole: while a new testimonial's photo is coming, the screens keep the
last testimonial, words and photo, so a new name never shows with the last person's face.

## Your own slides

Any slide can follow live values. `slide SONG N` lists a slide's objects by number and name.
`slide link` says what each follows:

```sh
sp slide link "Sunday" 1 Total fields
sp slide link "Sunday" 1 Progress fill fundraiser.raised / fundraiser.goal
sp slide link "Sunday" 1 Photo picture testimonial.photo
sp slide link "Sunday" 1 Name show-when testimonial.name
sp slide link "Sunday" 1 Name off show-when
```

- `fields`: a text box's words with fields in braces, such as
  `{fundraiser.raised:money} raised of {fundraiser.goal:money}`, show the values.
- `picture PATH`: a picture shows a picture value in its place, cut to its mask.
- `fill PATH` or `fill PATH / PATH`: a shape is drawn to that share of its width, from its left
  (from its right when flipped), from 0 to 1. A bar for a total out of a goal.
- `show-when PATH`: the object shows only while that part of a value holds something: not
  empty, and not `false`, `0`, `no` or `off`.
- `off [fields|picture|fill|show-when]`: takes one off, or all of them.

Use `all` for the slide number to link the object on every slide that has it.
