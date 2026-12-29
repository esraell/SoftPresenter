# SoftPresenter

**SoftPresenter is a free app that puts song words, Bible verses, pictures and videos on your church's screens.** One volunteer runs the service from a Mac, Windows or Linux computer.

[**Download**](https://github.com/esraell/SoftPresenter/releases/latest) · [Website](https://softpresenter.com) · [Getting started](docs/getting-started.md) · [How to…](docs/help/README.md) · [Ask a question](https://github.com/esraell/SoftPresenter/discussions)

![The Service view: the Sunday Morning playlist open on Showers of Blessing, its slides in English with the Russian under each, the second verse on screen over a background picture, two timers and the media bin](docs/images/home.png)

## What you can do with it

- **Show songs in one language or two.** The translation sits under the words, so people who sing in English and people who sing in Russian or Ukrainian read the same slide.
- **Show Bible verses.** Type `John 3:16` and press Enter. Four Bibles come with the app, and 77 more in 29 languages can be added for free. Up to four translations fit on one slide.
- **Play pictures and videos,** behind the words or on their own, and loop announcements before the service.
- **Give the band its own screen** with the words, what comes next, a clock and a timer.
- **Send the words to your livestream** over NDI or a Blackmagic DeckLink card, as a lower third if you like.
- **Run it from a phone or tablet** on the church's network.
- **Bring what you already have:** songs from SoftProjector, Word and text files, and PowerPoint slides that come click by click and that you can still edit.

It costs nothing, needs no account, and your songs stay on your computer. [Everything it does](docs/features.md) is listed area by area.

## What it looks like

<table>
  <tr>
    <td width="50%"><img src="docs/images/bible.png" alt="The Bible page: Psalm 23 in the King James Version with the Russian Synodal under each verse, numbered Psalm 22 there, verse 1 highlighted and on screen, beside the list of books, chapters and verses"></td>
    <td width="50%"><img src="docs/images/stage.png" alt="A stage screen: the words on screen in English and Russian, the next slide below them in smaller, yellow type, a sermon timer at the top left and the clock at the top right"></td>
  </tr>
  <tr>
    <td align="center">The Bible in two translations, lined up verse by verse even where the numbering differs</td>
    <td align="center">A stage screen, as the band sees it</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/lower-third.jpg" alt="A stream screen laid out as a lower third: two lines of English in white with the Russian under them in grey, low on a blurred picture of a room with soft lights that stands in for the camera"></td>
    <td width="50%"><img src="docs/images/powerpoint.png" alt="A PowerPoint file brought in as five slides, under a Message header in the Sunday Morning playlist, with its second slide on screen"></td>
  </tr>
  <tr>
    <td align="center">A livestream lower third, from a screen of its own (here over a stand-in for the camera picture)</td>
    <td align="center">Sermon slides from a PowerPoint file, brought in as slides you can edit</td>
  </tr>
</table>

## Get it

| Your computer | Download from the [latest release](https://github.com/esraell/SoftPresenter/releases/latest) | Then |
|---|---|---|
| Mac, macOS 11 or later | the `.dmg` | open it and drag SoftPresenter onto Applications |
| Windows 10 or 11 (64-bit) | the `-setup.exe` | run it; no administrator password is needed |
| Linux (Ubuntu 22.04, Mint 21, Debian 12, or later) | the `.deb` | `sudo apt install ./softpresenter_*_amd64.deb` |

The first start asks for your languages, songs, Bibles and screens. After that, [Getting started](docs/getting-started.md) walks through a whole service.

Churches run their Sunday services with the Mac and Windows versions. The Linux version is newer and has had less use.

## Works with

NDI, Blackmagic DeckLink (Mac and Linux), Canva, TimelyChurch, VoxLive captions, a Blackmagic ATEM switcher, an Allen & Heath CQ mixer, a Stream Deck XL (Linux), and AirPlay from an iPhone, iPad or Mac (unofficial, Mac and Linux). All of them are optional.

## Help and ideas

- **A question:** [Discussions](https://github.com/esraell/SoftPresenter/discussions)
- **A problem or an idea:** [Issues](https://github.com/esraell/SoftPresenter/issues/new/choose), or Settings › About › Report or Request… in the app, with no account
- **A security problem:** privately, as [SECURITY.md](SECURITY.md) says
- **What changed:** [CHANGELOG.md](CHANGELOG.md). **What may come next:** [the roadmap](docs/roadmap.md), with no promised dates

SoftPresenter sends small anonymous reports of how it runs and what goes wrong. You can read them and turn them off in Settings › About; [PRIVACY.md](PRIVACY.md) says exactly what they hold.

## For developers

[![Checks](https://github.com/esraell/SoftPresenter/actions/workflows/ci.yml/badge.svg?branch=master)](https://github.com/esraell/SoftPresenter/actions/workflows/ci.yml)

SoftPresenter is written in Rust and draws its slides on the GPU. With [rustup](https://rustup.rs) installed:

    git clone https://github.com/esraell/SoftPresenter
    cd SoftPresenter
    cargo run --release

- [Building](docs/building.md): what each system needs, packages, the parts of the code, and the checks to run
- [Contributing](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md)
- [Command line](docs/cli.md): `sp` runs the show from a script
- [AI assistants](docs/mcp.md): Claude and others can prepare a service and, when you allow it, run the screens
- [Remote API](docs/remote-api.md), the [map of the app](docs/app-map.md), and [AGENTS.md](AGENTS.md) for AI coding agents

## Support SoftPresenter

SoftPresenter is free and open source, and it stays that way. It is built and tested in spare time,
on real church services. If it serves your church, you can help keep it going through
[GitHub Sponsors](https://github.com/sponsors/esraell), once a month or once.

What sponsorship pays for:

- **Code signing for Mac and Windows**, so both systems can name who made it when you install it.
- **The servers** that deliver updates and receive problem reports.
- **Test machines**: older Macs and Windows PCs, so it keeps working on the computers churches already have.

Not able to give? Telling another church about it, reporting a problem or translating helps just as much.

## Licence

SoftPresenter is free software under the GNU General Public License, version 3 or (at your
option) any later version ([`LICENSE`](LICENSE)), with an additional permission for the NDI and
DeckLink libraries that people install themselves
([`ADDITIONAL-PERMISSION.md`](ADDITIONAL-PERMISSION.md)). Anyone may use it, change it and pass
it on; a version passed on stays under the same licence. [`NOTICE.md`](NOTICE.md) lists the
parts that are not SoftPresenter's own.

The Bibles keep their own terms ([docs/licences/bibles.md](docs/licences/bibles.md)); FFmpeg (an
LGPL build inside the app) runs as a separate program and NDI's runtime is opened at run time, never linked
([docs/licences/ffmpeg.md](docs/licences/ffmpeg.md), [docs/licences/ndi.md](docs/licences/ndi.md)).
NDI® is a registered trademark of Vizrt NDI AB.

AirPlay (showing an iPhone, iPad or Mac screen) is unofficial: a separate program does it
([docs/licences/screen-mirroring.md](docs/licences/screen-mirroring.md)). AirPlay, iPhone, iPad,
Mac and Apple TV are trademarks of Apple Inc. SoftPresenter is not made, licensed or endorsed by
Apple.
