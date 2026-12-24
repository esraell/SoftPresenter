# Privacy

SoftPresenter is free and open source, and it has no accounts. Your songs, Bibles, pictures,
videos and settings stay on your computer. This page says what leaves it.

## Anonymous reports

SoftPresenter sends the SoftPresenter project small anonymous reports of how it runs and what
goes wrong, so problems on computers we never see get found and fixed.

**Whether they start on or off depends on where your computer says it is.**

- **In the European Union, Iceland, Liechtenstein, Norway and the United Kingdom they are off
  unless you turn them on.** The setup's last step, Ready, shows their switch Off and invites you to
  turn it on; an install updated from a version without them stays off and is told nothing,
  since nothing is on. Nothing is counted, kept or sent unless you switch them on.
- **Everywhere else they are on unless you turn them off.** The setup shows them on, on its
  last step (Ready), with the key that turns them off. An install updated from a version without
  them gets a notice once, "Anonymous reports are on…", with **Turn off** beside it. Nothing
  is counted, kept or sent until you have passed that step or been shown that notice, and
  nothing goes in the first minute after it: turn them off there and nothing ever left your
  computer.

"Where your computer says it is" is its *region* setting, not its language: a Mac's region
(System Settings › General › Language & Region), Windows' Country or region, and on Linux the
territory of its locale (`de_DE`). The region is read on your computer only to choose this
starting point; it is never sent and not kept. **If the computer doesn't say where it is,
reports start on**, with the step or the notice as above. Once you have chosen On or Off, your
choice is kept and always wins, wherever the computer is taken.

### Turning them off, and seeing what is sent

- **Settings › About › Anonymous reports**: the On/Off key. Off stops at once, and deletes any
  report that was waiting to be sent. A report that was already on its way may still arrive. If
  the choice can't be saved, SoftPresenter tells you and keeps trying.
- **See what's sent**, in the same place (What the reports send, on the setup's last step), shows the next
  regular report as it stands now. A crash report, or one already waiting, isn't shown there.
  `sp reports show` prints the same in a terminal; `sp reports off` and `sp reports on` switch
  them.
- **Reset my anonymous id** gives the install a new random number and deletes any report
  that was waiting. Later reports still describe the same computer.

### What is sent

- The app's version and which exact build it is (the commit it was made from, the same for everyone
  with that build), and the system (macOS, Windows or Linux, and its version).
- The kind of computer: the processor's name, architecture and number of cores, the memory in
  gigabytes, the graphics card, its driver, the graphics library it draws with and its kind, how
  many graphics cards of each kind there are, how pictures wait for the display, and
  each display's size, scale and refresh rate and which is the main one.
- How many screens are set up and on, and whether they go to a display, a window, NDI or a
  DeckLink card; whether NDI, DeckLink and FFmpeg are there; the app's language.
- For each minute it ran: how much processor and memory the app and the video player used, how
  busy the whole computer's processor was and the least free memory, which view was open, how many
  screens were on and how many of them filled a display or were in a window, how long the window and the screens took to draw, how many pictures they drew
  and how many weren't shown and why, how many keys, clicks and Remote Control actions (counts
  only), and what *kinds* of thing were on screen, as codes the program made up: `song`, `bible`,
  `video_1080p30`, `prop`.
- Things that happened, as codes with a number: a slow frame, how long it took, which step of
  drawing took longest and for how long, a freeze, a display plugged in, that a notice was shown (never its words).
- That the app stopped last time without quitting, and how: after a crash, while it was starting,
  while it was frozen, or unknown. Unknown can be Force Quit, a crash in a driver, a shut-down or a
  power cut. On a Mac and Windows, a crash in a driver is often also sent as a crash, below.
- How many times each view and menu command was used: `view_bible: 7`.
- Lines from the log that report a problem with the graphics, the screens or video playing,
  and only those that can't hold a name: a line with a quotation, a file name, a folder or
  anything not in plain English letters is left out whole.
- A crash: where in the program it happened, the name of the part of the program (its thread),
  the program's own steps that led there, and the crash's message, but only if it can't hold a
  name. For a crash outside the program's own code: the kind of crash, and which system or driver
  files it happened in, by file name and position, as the Mac or Windows wrote them down.
  SoftPresenter itself is called "softpresenter", and any other file is only called "other".
- How many rows were left out, when a report was too long.
- A random number made up for this install, so reports from the same install can be read
  together. It is not made from anything about you or your computer, it says nothing about who
  you are, and you can reset it.
- A second random number, new each time the app starts, so reports from the same run can be read
  together.
- When the report was made, how long the app had been running, and whether the app is a finished
  release or a development build.

### What is never sent

The words or titles of your songs. Bible text. The names of your own files, folders, displays,
screens, NDI sources or devices. The names of people or of your church. Your computer's name or
model, or your user name. IP or MAC addresses. Remote Control devices, passwords and keys. The
log itself. Anything you typed.

The report has no place for these: it is built from a fixed list of fields
([docs/anonymous-reports.md](docs/anonymous-reports.md) lists every one), the app checks each
report against that list before it is kept, and the server refuses any report with a field it
doesn't know or with text that looks like a folder, an address, a link or a key.

### Where it goes, and how long it is kept

Reports go over HTTPS to a server the SoftPresenter project runs on Cloudflare
(`reports.softpresenter.com`). The server keeps the report and the time it
arrived for **90 days**, then deletes it. It does not keep your IP address or your country, and
its request logs are switched off. Only the project's owner can read the reports. They are not
sold, shared or used for advertising.

To have an install's reports deleted sooner, open an
[issue](https://github.com/esraell/SoftPresenter/issues/new/choose) with its anonymous id
(Settings › About › See what's sent shows it as `install_id`; so does `sp reports`).

### When

While reports are on, SoftPresenter sends one:

- about a minute after it starts, and then every fifteen minutes. After a freeze the next one can go
  sooner, but not within five minutes of the last, and not while other reports wait;
- when it quits, or can't start;
- after a crash;
- at the next start, if it stopped without quitting. That report has what was noted up to about the
  last minute, and how the app ended.

For this, SoftPresenter keeps a few small files on your computer while reports are on:

- the next report, saved about once a minute, and sooner after a freeze;
- empty files that mark that the app is starting, is frozen, had a crash or has quit;
- the number your system gives the running app, which is never sent;
- after a crash, its message and steps, until the report is made from them. The message could quote
  something that was open in the app. It is checked when the report is made, and left out if it could
  hold a name.

They are deleted when the app quits, except a report or a crash that had no time to go. The next start
sends that, if reports are still on. When a crash ends the app, a small second part of SoftPresenter
sends the crash within seconds, if reports are still on; if it can't, the next start does. It has no
window, waits while the app runs, and closes with it or a few seconds after a crash.

A report can also wait on your computer:

- when there is no network. At most a quarter of a megabyte waits; the oldest are deleted first;
- when the app quits, or can't start, before your computer has said what it is (its system,
  processor and memory). That takes a moment, longest on Windows. The next start adds that and sends it, if reports are still on.
  If that start is over too before your computer has answered, the report can go without it.

Turning reports off, or resetting your anonymous id, deletes all of these files. Sending never holds
up the screens or the window while SoftPresenter runs. Closing SoftPresenter can wait a little over
two seconds for the reports to finish. If SoftPresenter can't start, it can wait up to three seconds before it
says so, to know whether reports are on, and up to three more for the report before it ends.

## Reporting a problem or asking for something

Report a Problem or Ask for Something (Report or Request… in Settings and in Settings › About,
and the last card of Settings › Integrations) sends something only when you press Send:

- What you typed in its three fields, and which kind it is: something isn't working, an idea,
  or an app or device to connect.
- SoftPresenter's version and the system's name (macOS, Windows or Linux).
- While **Include this computer's details and its recent log** is ticked (it is unless you
  untick it), also:
  - the computer, as the anonymous reports describe it: SoftPresenter's version and the commit
    and channel it was built from, the system, its version and the processor's architecture, the
    processor's name and number of cores, the memory in gigabytes, the graphics card, its driver,
    the graphics library it draws with and its kind, each display's size, scale and refresh rate and which is the main one, how many
    screens are set up and on and whether they go to a display, a window, NDI or a DeckLink card,
    whether NDI, DeckLink and FFmpeg are there, the app's language, and how long it has been
    running;
  - up to the last 200 lines of the app's log that pass the anonymous reports' cleaning: only
    lines about the graphics, the screens' drawing, the window and video playing, and none that
    holds a quotation, a file name, a folder, an address, a link, a time of day or anything not
    in plain English letters (such a line is left out whole, never shortened). Each line has the
    seconds since SoftPresenter started instead of the clock time.

**See What's Sent**, beside the tick, shows all of it in words before you send, and what it
shows is what goes. Unticked, only what you typed goes, with the version and the system.

Nothing else is added: no name, no email, no install id, no session id. The app adds none of
the words or titles of your songs, no Bible text, and no names of your files, folders,
displays, screens, NDI sources, devices, your computer or your user name; what you type
yourself is sent as you typed it.

It goes over HTTPS to the same server as the reports (`reports.softpresenter.com`), which keeps
what was sent with the time it arrived. The computer's details and the log are deleted after
90 days; what you typed, its kind, the version and the system are kept until the project's
owner deletes them. The server does not keep your IP address or your country, and its request
logs are switched off. Only the project's owner can read them. Nobody writes back.

## What else uses the network

Other features use the network when you switch them on or ask for them, such as downloading a
Bible or a free songbook, NDI, Remote Control and AirPlay on your own network, VoxLive
captions and Canva Sync. Each talks to the service it names, and none of them sends the reports
above. Two things happen without asking. Once a day SoftPresenter asks GitHub whether a newer
version is out (never while anything is on the screens; Settings › About turns it off), and a
copy that can update itself downloads a newer version from SoftPresenter's release on GitHub,
checked before it is kept, and puts it in only when you say so. A check and a download send
nothing but the request and "SoftPresenter/<version>" as who asks. Checking the download's
signature, Windows may ask Microsoft whether the signing certificate was revoked, and macOS may
ask Apple whether the app was notarized: the system's own requests, which carry nothing of
SoftPresenter's. And on Windows, when the
app's own copy of FFmpeg (which plays videos) isn't in your user folder and can't be copied
there from beside the program, the app downloads the same FFmpeg from SoftPresenter's own
release on GitHub (25 MB, checked before it is used); it sends nothing but the request for that
file. [docs/features.md](docs/features.md)
says what each one does.

## Changes to this page

This page changes in the open, with the code: its history is in the repository.
