# Run the show from a Stream Deck XL (Linux)

On Linux, SoftPresenter can put its own keys on a Stream Deck XL, with no other program. Other models haven't been tried. On a Mac or Windows this isn't there yet.

1. Plug the Stream Deck into the computer.
2. Open **Settings › Integrations › Stream Deck**. The deck is listed under **Decks**.
3. Switch it on.

The keys are **Previous**, **Next** and **Clear**, then your props and your macros. A prop's key is lit while the prop is on the screens. When they don't all fit, the last two keys turn the page.

**Brightness** sets how bright the keys are.

**If another program is using the deck,** SoftPresenter names it and takes the deck once that program closes. Switch the deck off here to leave it to the other program.

**If it says this account may not use the deck,** unplug it and plug it in again while you are signed in at the computer. If you built SoftPresenter from source, install [this rule](../../packaging/linux/udev/70-softpresenter-streamdeck.rules) first. The file says how.

To make keys of your own, see [A Stream Deck](../cli.md#a-stream-deck) in the command line guide.
