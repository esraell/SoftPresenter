# Show a total or a list from another program

A fundraiser's total, a name or a list of prayer needs can show on a slide and follow the numbers as they change. SoftPresenter calls these live values.

For now they are set up from the command line, so this takes somebody who is at home in a terminal. After that, nobody has to touch it during the service.

This example shows a total on slide 1 of a presentation called Fundraiser:

1. Make the value:

       sp value add raised kind=number 'prefix=$'

2. Type the words in a text box on the slide, with the value's name in braces: `Raised so far: {raised:money}`
3. Tell the box to follow live values:

       sp slide link Fundraiser 1 main fields

4. Set the number. The slide on the screens changes at once:

       sp value set raised 15200

SoftPresenter can also fetch the numbers by itself, from a web address or a file. [Live values: sources](../live-values-sources.md) says how.

A [fundraiser with a progress bar, photos and prayer needs](../examples/fundraiser/README.md) is ready to try. Every command is in the [command line guide](../cli.md#live-values).

**On a stream,** a live value has an overlay page of its own: see [Show the words over your stream](overlays.md).
