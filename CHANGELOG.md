# What's new in SoftPresenter

What changed in SoftPresenter, newest first, for the volunteers who run services and the people testing it.
Version 1.0.0 is the first release. The 0.x builds before it were for testing.

## Unreleased

Nothing yet.

## 1.2.0 — 30 December 2026

PowerPoint slides now go through their clicks as they were built, and much more of a PowerPoint file comes in, such as its tables, charts, diagrams, shapes and videos. Announcements can start from any slide, and a countdown can run by itself on the days you choose. Pictures and videos from a USB stick are copied into the library. The Remote Control page is new on phones, keeps your place and shows the slide you pressed. The first-time setup is clearer.

### New

- **PowerPoint slides come click by click.** What comes and leaves at a click in PowerPoint now does so here with Next: a picture, a box, or its lines one by one, also where two boxes take turns. What follows by itself after some seconds does that here too. Things fade, fly in or zoom in; other effects come as a fade. A move, a change of colour or size, and the parts of a chart or diagram that come one by one are left out, and the slide gets a Check tag. A slide that goes on by itself in PowerPoint waits for Next here and gets a Check tag. A file you brought in with an older version must be imported again to get its clicks.
- **Steps, Show All and Everything at Once.** A slide that comes click by click says how many steps it has and which one is on, in the window and on the phone page. Show All shows the rest of it at once. With Animation › Everything at Once in a presentation's menu, its slides have everything on them from the start; As in the File brings the clicks back.
- **Tables from PowerPoint.** A table on a PowerPoint slide used to be left out. It now comes in with its colours, borders and merged cells. Each cell with words is a text box you can edit. Dotted and dashed borders come in as plain lines.
- **Charts from PowerPoint.** Column, bar, line, scatter, pie, doughnut and area charts come in with their titles, names and numbers. Every bar, line, slice and word is an object on the slide that you can change. They no longer follow the spreadsheet, and a 3-D chart comes in flat. A slide with a chart that SoftPresenter can't draw, or that should be compared with the original, gets a Check tag.
- **Videos inside a PowerPoint file.** A video in the file is copied into the library and plays in its place on the slide. If it waits for a click in PowerPoint, it starts with Next here, and one that plays once stops on its last picture. If this computer can't play the video, its still picture comes in and the slide gets a Check tag.
- **More presentation files.** Presentations saved as .pptm, .ppsm or .potx come in like a .pptx. Macros in them are never opened.
- **Presentations as pictures.** New Slides, Files now asks what you want: slides you can edit, or pictures that look exactly like the original. For pictures you can now choose a PowerPoint or Keynote file too, not only a PDF. This needs an app on the computer that opens the file, and SoftPresenter says beforehand if there is none.
- **Pictures and videos from a USB stick are copied into the library.** This also goes for an outside disk and a network share, so they still show when the drive is gone. The tile says how far the copy is. Nothing is copied while a video or a live input is on the screens; if that lasts ten minutes, a notice says to leave the drive in. SoftPresenter asks first when it is more than 20 GB. If you take the drive out too early, the copying goes on when it is back. For a file on the computer's own disk, choose Copy into the Library in the item's menu, or use `sp media copy`.
- **Start announcements from any slide.** Play on Announcements Layer from This Slide, in a slide's menu, plays that song round and round over the slides, starting there. Clear Announcements stops it, and so does putting a slide on screen.
- **A media playlist can always play as announcements.** Tick Always Play on Announcements Layer in the playlist's menu. A click on the playlist, or on a picture in it, then plays over the slides instead of behind the words. The playlist says so above its pictures.
- **Your own time for each picture.** In a media playlist, Show For and Each Picture now have Another Time…, where you type any number of seconds, up to an hour. Type 0 for the usual time.
- **A key for a stage layout or a macro.** In Settings › Keys, a key can now switch the stage screens to a layout or run a macro. The key shows beside the layout or macro and stays when you rename it. If you delete the layout or macro, its key does nothing and says so. Thanks to lillianaleksandra on GitHub, who had the idea for this and the three above it (announcements from any slide, a media playlist as announcements, your own time for each picture) and built them first in a separate copy.
- **Countdowns for a day of the week.** A countdown to a time of day can be set to chosen days, such as Sunday 10:00, and counts by itself on them. It goes on a screen only when somebody shows it.
- **Clear after zero.** A countdown can leave the screens by itself after it reaches zero: the message or prop that shows it, or its box on a slide. This is off at first.
- **New Song and New Slides.** These two keys, under the library's list and in the File menu, take the place of New Presentation. Command-N (Ctrl-N on Windows and Linux) makes a new song. An empty library shows four ways to begin: New Song, Find songs on this computer, Free songbooks and Import files.
- **A code to scan for the Remote Control page.** Settings › Phone remote shows a code for the phone's camera, so nobody has to type the address. The code holds only the address; the phone still asks for the password. The first time, SoftPresenter asks you to choose a password once.
- **Tap a verse on a phone's Bible page to show it.** Look up a verse and its whole chapter is listed, with that verse in sight; Next goes on from it. Books lets you tap a book and a chapter instead of typing. If Show a slide with is set to A Double-Click in Settings › Keys, the first tap puts a ring around the verse and the second shows it. Scrolling never shows one.
- **"Words + video" over the preview.** The preview says this instead of "On screen" while words lie over a video that has sound, so you notice a verse left over a film. Press Slide or Media to take one of them off.
- **A notice when there is no graphics driver.** The screens are then slow. A notice in the window, Settings › Screens and Ready for the service? say so, and what to install.
- **A notice when something deleted was to start.** When a slide or a macro starts a picture, video or presentation that was deleted, the notice says which song or macro it is, so you can choose again. Before, nothing happened and nothing said why.

### Better

- **PowerPoint slides keep their look.** Letters keep their shadow, outline, spacing and gradient, and raised letters, small capitals, links and a colour behind words come in. Shapes keep patterns, dashed lines and gradients with all their colours, and take the fills, lines and shadows of the file's theme. Pictures made grey, two-toned or paler look as they do there.
- **Lists and columns from PowerPoint.** Each line of a list keeps its own indent, its dash, dot or number with its colour and size, the space around it and its side, and longer lines continue under their words. Words set in columns come in as columns. If you edit such a box in SoftPresenter 1.1.0 or older, its words stay and these looks go.
- **Bent words from PowerPoint.** Words that a PowerPoint file bends along an arch or a circle, or pulls into a shape such as a bulge, come in bent, not straight. WordArt that fills its box comes in as large as it was. A slide with one of the rarer forms gets a Check tag, so that you compare it with the original.
- **A PowerPoint import says more about what is missing.** A slide gets a Check tag when words on it are missing, or when something of its animation is left out. For a file with a password, SoftPresenter asks for a copy without one.
- **The stage follows the clicks.** With a slide that comes click by click, Current Slide on the stage shows the words that are on the screens now, and Next Slide shows what the next press brings. Before, the stage showed all of the slide's words from the start. The text files and other outputs for a stream follow the clicks too.
- **Previous goes back to a finished slide.** A slide whose parts come at a click is shown whole when you go back to it, and Previous then takes the clicks back one at a time. It used to start again from its first click. Show Again brings a slide back at the click it was at.
- **Dragging a presentation over the window.** On a Mac, the playlists and libraries now show for it, as they do for songs, so you can drop it on the one you want.
- **The Remote Control page on a phone is new and simpler.** Tap a name to open it, and tap its words or its picture to show it. Four places stand at the bottom: Service, Bible, Media and More. A small picture of the screens stays at the top, with one Clear key for the words and one for the picture. Clear All, Prev and Next are in reach everywhere, and Next says what comes next. Held sideways, the phone has the same keys at its sides.
- **Videos on the phone.** Pause, Start Over and Sound Off are keys with words, in Media and on the video's own page.
- **Your messages and timers on the phone.** More has your saved messages and timers ready to use, and a key each to turn the Audience and Stage screens off and on.
- **The first-time setup.** Every step shows what is chosen the same way, and Back and Skip stay in one place. Songs lists the free songbooks in your church's languages first. The last step says when you have no Bible in your language yet, and has a Choose key. In a small window it shows all its tips.
- **Names of the displays.** Identify Screens also shows the name of the display each screen is on. A display without a name of its own is "Display 2" instead of a long number.
- **The Windows installer.** Its headings use Windows' own font, German and Spanish use the same friendly form as the app, and its last page says what to do next. The uninstaller says what it is about to remove and what stays, before you choose.
- **The right side in a low window.** It now scrolls as one page: the preview and the keys keep their full size, and Clear All stays in sight, at the top or the bottom. While it scrolls, a click no longer presses what has just come under the pointer. A tool opened with its keyboard shortcut or from the View menu scrolls into sight.
- **Video controls.** Opening CONTROLS no longer makes the preview smaller. The box always opens at its full height, and the key that plays the whole video again says so in words. In the narrowest box the keys that jump back and forward stand further apart.
- **Hiding a box on the slide on screen.** Only that box fades out, or back in. The slide's transition isn't played again, and its builds don't start over.
- **Video, NDI and cameras behind a slide.** They take less work from the graphics. A Dissolve or fade to one, or between words over one, no longer draws both slides again at every step.
- **The clock at the top of the window shows the seconds again.** On a computer without a working graphics driver it stays without them.
- **Finding a song on the Remote Control page.** The search box finds every song in your library by its title or its words, in any order, and puts the best match first. Before, it found only songs you had already opened there. If nothing is found, a key takes you to All Songs.
- **The Remote Control page on a slow network.** It opens faster, and a phone's taps are no longer held up while a video plays.
- **Esc in the box for a Bible reference clears the screens with one press.** With something on screen, it does what Esc is set to do in Settings › Keys, and the verse you typed stays ready for Enter. If the list of books is open, Esc closes only the list.
- **Bad videos in one notice.** When several videos in the media bin can't be played on this computer, one notice says how many.
- **Switching a screen on.** It holds up the other screens for less long.
- **The overlay address /overlay/timer.** With no name after it, it shows the first timer in your list. With several timers it may show another one than before; put the timer's name in the address (/overlay/timer/NAME) to choose it.
- **The mixer's card says which mixer works.** In Settings › Integrations, Mixer is now called Allen & Heath CQ, and its page names the models: CQ-12T, CQ-18T and CQ-20B.

### Fixed

- **Diagrams in a PowerPoint file.** The words of a diagram (SmartArt) used to be left out. The diagram now comes in with its shapes, where it was, and you can edit its words. When the file keeps no drawing of it, SoftPresenter draws many of them in their own form, and the others as even boxes in the diagram's colours.
- **Words from PowerPoint stay in their place.** Empty lines above the words are kept where there is room for them, so the words no longer slip out of place. Lines no longer break that don't break in PowerPoint, and only the lines that have a dot there get one. A coloured box without words comes in too.
- **Words from PowerPoint keep their size.** One line a little too long no longer makes all the words of its box smaller: it goes onto a second row where there is room, as in PowerPoint.
- **A song line a little too long, with an empty line under it.** It is now made a little smaller to stay on one row, like any other line of a song. Until now the empty line made it break.
- **Shapes, lines and arrows in a PowerPoint file.** Shapes drawn by hand now come in, and so do nearly all of PowerPoint's ready-made ones: arrows, speech bubbles, stars, ribbons, flow chart shapes and more. Lines keep their arrowheads, dashes and bends. A slide with a shape that is still missing gets a Check tag.
- **Words changed with a command keep their styles.** `sp object set … text=` used to take the bold, colour and size off every word in the box. Words that stay the same now keep them.
- **Pictures, turned words and equations in a PowerPoint file.** A picture inside a shape and an equation now come in, and words written up or down the side of a box stand as on the slide. A picture is cut to its shape where SoftPresenter can draw that shape, and an equation comes in as a picture or as plain letters.
- **Older pictures and icons in a PowerPoint file.** Many icons, equations and pieces of clip art kept in old Windows formats (WMF and EMF) now come in, and so do many icons kept only as SVG. An embedded object, such as a sheet, comes in as the picture PowerPoint shows of it. One that SoftPresenter can't read is left out, and the slide gets a Check tag.
- **Faded backgrounds from PowerPoint.** A slide's background picture that is faded, or partly clear, no longer comes in much too dark. It now lies on white, not on black.
- **Lists, titles and outlines from PowerPoint.** A list whose lines start with small pictures keeps them. A title or text box with a shape style keeps its fill, line, shadow and the colour of its words; before, white words could end up on a white slide. An outline whose colour was changed keeps its width.
- **Colours of older PowerPoint files.** A PowerPoint file that began as an old .ppt now has its own colours. Before, it could come in with the wrong ones, such as a black background instead of a blue one.
- **Strict PowerPoint files.** A file saved as "Strict Open XML" now comes in with its slides.
- **Very large presentations.** One that is too large is no longer missing from the library after a restart. Four times as much fits now, and SoftPresenter says when something doesn't fit. If your last changes couldn't be saved for that reason, the next start says so. A copy with them is in the library's Not saved folder, but SoftPresenter can't open one that large.
- **Dragging files onto the open playlist.** On a Mac, its row in the list of playlists now lights up under the pointer, like every other playlist's.
- **Tapping a slide on the Remote Control page.** The slide you tap is the one that goes up, even if somebody at the computer has just added, moved or deleted slides. If the slide has been deleted, nothing goes up and the page says so. A tap also no longer gets lost when news from the computer comes at that moment, or when a second finger rests on the screen.
- **The slide list on the Remote Control page stays in place.** It no longer moves under your finger when the playlist changes above it.
- **Enter on the Remote Control page.** It shows the slide you marked, or else the open item. After a click or a right-click in Chrome or Edge it could press the last key again or show the slide you had right-clicked. The marked slide stays marked when its song is changed at the computer.
- **Next on the Remote Control page.** If the marked slide has just been deleted, the page says so and puts nothing up; press Next again to go on.
- **Holding a slide on an Android phone.** In Chrome, a slide you hold on the Remote Control page for half a second or longer goes up once, when you let go. Before, nothing happened.
- **Switches on the Remote Control page.** If somebody at the computer pauses the video or the music just as you press Pause, the page no longer starts it again. If another video comes on as you press, the press doesn't land on the new one.
- **Messages on the Remote Control page.** New words typed over a message on screen are the ones sent. Hide takes off only the message you read there, also when two have the same name.
- **Large libraries and long playlists on the Remote Control page.** All Songs no longer freezes the page with thousands of songs. With more than 40 items in a playlist, the page no longer refuses a tap and says "Too many commands at once; slow down."
- **After the phone's lock.** The page connects again as soon as you unlock the phone or the Wi-Fi is back. It could take up to half a minute and say "Connected" meanwhile. When many phones come back together, they all find a place.
- **Links to the Remote Control page.** A link on another website no longer asks a remembered phone for the password again.
- **Holding Esc or Return.** Holding Esc closes one thing, such as a menu or Settings, and no longer goes on to clear the screens. Holding Return no longer answers a question that has just opened.
- **A verse typed and left without Return.** Typed in the box for a Bible reference, it is now ready all the same, and Enter puts it on screen. With no verse ready, Enter in the Bible view says so. A click on a book in the list puts it in the box. Show Again brings back the verse you cleared, even when you had already typed the next one.
- **Second translations.** Whole chapters no longer stand a verse off in Segond, Kulish's Ukrainian Bible, the Geneva Bible and the Reina-Valera beside other Bibles: Exodus 22, 1 Samuel 24, Nehemiah 4 and about forty more. Job 38 to 41 in some of them is still off. With the Russian Synodal Bible first, a verse that is two in English has the words and numbers of both beside it, and the end of a passage is no longer left out. Revelation 20:7-9, Esther 1:6-8, Psalm 87:1 and the end of Romans now stand beside the right verses too.
- **References without words.** When the second Bible has no words for a verse, its reference is left off that slide too.
- **Next after changing the first Bible.** It keeps its place in 2 Corinthians 13 and Proverbs 13. "Romans 16" is found with the Russian Synodal Bible first.
- **Kept passages.** A passage in a playlist or the History opens at the same verses when another Bible with the same way of numbering is in use.
- **Bible files with short or unknown book names.** A Russian or Ukrainian Bible file no longer comes in with its books under each other's names. A book SoftPresenter can't place is left out, and the message after the import names it.
- **A Bible isn't lost while it is replaced.** The earlier copy goes to the Trash only once the new one is in, and comes back by itself otherwise.
- **What the Trash won't take.** Files that the computer's Trash refuses now go into the library's "Removed" folder, and a notice says so. Before, a song deleted on such a computer came back at the next start. Nothing is erased: what is in the folder takes up room until you delete it.
- **Importing a deleted song again.** This works now, and Find songs on this computer finds the song. Words still open in Edit Words when a song is deleted are in its file in the Trash.
- **A drive that is unplugged during a slideshow.** The picture on the screens stays, and a notice says how many pictures are missing. The slideshow goes on by itself once the drive is back. Before, the Announcements layer could show a grey box with a cross.
- **Pictures added half copied.** When the copying of a picture file stops for a while and then goes on, the media bin reads the picture again, for about 40 minutes. A picture shown on the Announcements layer meanwhile becomes whole on the screens by itself.
- **A picture whose file doesn't answer.** It no longer holds up the other pictures on the screens, for example when a network share hangs.
- **Followed folders.** Pictures this computer can't open, such as an iPhone's HEIC pictures on Windows, are named in a notice. IMG_2 now comes before IMG_10.
- **Text that comes a paragraph at a time by itself.** The last paragraph no longer stays away.
- **Next no longer passes over what is still to come.** Where something on a slide comes by itself after some seconds, Next pressed before that went on without it. It now shows it first.
- **On Windows, a screen switched on or added while a slide is up.** It shows the slide. Before, it often stayed white until the next slide or a Clear, as seen on a computer with Intel graphics.
- **On Windows, a screen set to a window and then back to its display.** It fills the display again. Before, it stayed a window with its title bar, though SoftPresenter said it filled the display.
- **On a Mac, a screen set back to a window.** The window shows again after the screen was set to the main display, or to one that isn't connected. Before, it stayed hidden.
- **Video with an NDI screen on.** It no longer drops many pictures.
- **Looping .ts and .mkv videos.** A .ts, .m2ts or .mts video that loops stood on its last picture for up to a few seconds each time it began again. In some .mkv videos the sound fell a little further behind the picture each time round.
- **Camera, DVD and .ts videos start at the right place.** With a start point, or after a jump, their pictures could begin several seconds too late.
- **Some AVI and FLV videos start where they should.** Their first seconds could be missing or stand still, and some weren't played at all. Some AVI videos set to loop froze after the first time through. In a looping FLV video the pictures ran ahead of the sound, a little more each time.
- **A double-click on Stop.** Under the preview, a double-click on the Stop of Identify no longer turns off the sound of the video behind it.
- **A swipe over a slider.** On a touch screen, a swipe up or down that begins on a volume or position slider no longer moves it.
- **Tokens in messages.** A message with {clock} or {timer:Name}, the old way to write them, now shows the time and the timer. If the timer is gone, the screens leave its place empty and the Messages tab says so.
- **Countdowns to a time of day, for other programs.** The timer's text file and OSC now give the time left, not the time since the countdown was started. Changing a running countdown to a time that has just passed no longer sets off what is meant to happen at its end.
- **Live values in the text files for a stream.** words.txt and the other outputs had the name of a live value in braces. They now have its words, as the screens do.
- **Timer names.** A long name on a timer's card no longer breaks in the middle of a word, and a name cut short shows whole when the pointer rests on it.
- **Opening SoftPresenter again right after closing it.** On a slow computer it waits until the last one has closed, then opens by itself. On Linux with an NVIDIA graphics card, SoftPresenter could stay in memory after Quit and not open again; it now ends within about ten seconds. Your songs and settings were saved.
- **Starting on a Windows computer with Intel graphics.** Very rarely, SoftPresenter could stop answering while it started, or stay open after Quit. The two windows now come up one after the other, so the graphics driver no longer gets stuck there.
- **Windows without a working graphics card.** Closing SoftPresenter right after a change no longer ends in an error. Your changes were saved in any case.
- **An update when SoftPresenter hangs as it closes.** Once you have this version, a later update that is held up this way opens the version you had again, and it says that the update didn't go in. Until now, if the program stood still for more than a minute on a Mac or on Windows, the update was given up and nothing was open afterwards.
- **Linux without a graphics card.** SoftPresenter keeps answering your phone, Stream Deck and commands while you resize its window.
- **Move to Applications, on a Mac.** The keys of this window no longer run into each other in German and Russian, and it no longer speaks of Launchpad, which newer versions of macOS don't have.
- **The address in Settings › Phone remote.** The page keeps showing the address to type on a network without a router.
- **`sp test off`.** With a word after it, it takes the test pattern off again. 1.1.0 refused it. `sp go` and programs can name a slide by its id.
- **The Stream Deck card on a Mac or Windows.** In Settings › Integrations it now says "Linux only for now", because SoftPresenter works with a Stream Deck by itself on Linux only so far. It said "None plugged in" even with one plugged in.

## 1.1.0 — 26 December 2026

You can look up a Bible passage on a phone and show it, send pictures and videos from the phone, and take a playlist with its songs, pictures and videos to another computer in one file. A new key checks a playlist before the service. With each update, SoftPresenter copies your songs and settings.

### New

- **The Bible on a phone.** On the Remote Control page on a phone, Service has a Bible key. Type a passage in any of the app's languages (John 3:16, Johannes 3,16, Иоанна 3:16), read its verses in the translations chosen at the computer, and tap Show. Nothing reaches the screens before that, and the Bible page at the computer stays as it is. Next then goes on through the chapter, and the phone says what it brings. Thanks to melvinbraun2009-hash on GitHub, who built it first.
- **The Bible on a tablet or a computer's browser.** On the Remote Control page, the Bible page now finds a passage by its reference, by words, or by book, chapter and verse, and shows its whole chapter. A click on a verse puts it on the screens. With Show a slide with set to A Double-Click in Settings › Keys, the first click puts a ring around the verse and the second shows it. Enter shows the verse with the ring, and so does Space while nothing is on screen. While nothing is on screen, Next starts nothing there. Add to Playlist and a history are there too.
- **Arrange playlists from the Remote Control page.** On a tablet or computer, add songs, headers, placeholders, pictures and videos to a playlist, move them, take them out, and make, rename or delete playlists. On a phone, Reorder or Remove moves items up and down and takes them out.
- **Pictures and videos from a phone.** Add Media on the Remote Control page sends them from the phone into the media bin. A video can be any size, as long as 2 GB stays free on the computer's disk. A picture can have up to 200 megapixels. Before you delete one, SoftPresenter says where it is still used. Its file is deleted too, unless something still shows it.
- **NDI inputs from a phone.** Add Video Input on the Remote Control page lists the NDI sources on the network and adds one to the media bin. When the one on the screens gives no picture, the page says so. Cameras plugged into the computer are still added there.
- **A check before the service.** Ready for the service?, a key under Add to Playlist, checks the screens, the sound, the playlist's files and whether the words fit their slides. It says "All good" or lists what to fix, each with a key that takes you there. It also names what it couldn't check. Nothing changes on the screens, and Next and Clear work while its window is open. `sp ready` does the same.
- **Prepare at home, open at church.** Export… in a playlist's menu is now called Take to Another Computer. It puts the playlist's songs, pictures and videos in one file, and says what the file can't hold. To send only some songs, or a whole library's, pick them and choose Export… in a song's menu. You can untick songs you don't want in the file. On the other computer, Bring It In adds everything, and where a song is different there, both versions are kept. Choose Songs… shows each song beside yours, so you can leave some out or choose which version to use. Afterwards the notice has See Songs and Undo.
- **A safety copy before every update.** SoftPresenter first copies your songs, playlists, themes, settings and screens. If it can't make the copy when it updates itself, it says why and changes nothing unless you choose Update Anyway. If you install a new version yourself, the copy is made when that version first starts. Pictures, videos and Bibles aren't copied. In Settings › About, See the Copies… puts a copy back, and Go Back… returns to the last version, no older than 1.0.1. With the Linux package, Go Back… shows a command to type.
- **Songs from EasyWorship, OpenLP and Quelea.** SoftPresenter now imports songs from these programs. Use the Import files key (File › Import… on a Mac), or Find songs on this computer in Settings › Song files. From Quelea, export the songs as a song pack first. We have tried this with files made for testing, not yet with a church's own library.
- **Choosing what to bring over.** Find songs on this computer now has Choose Songs…, where you can leave out single songs or a whole library. If the library has playlists, Choose Playlists… lists them, and the ones you tick come in with their songs. If a library of .pro songs is an older one and a newer one is on the computer, SoftPresenter says so.
- **A report of each import, and Undo Import.** Settings › Song files keeps what Find songs on this computer brought in, what to look at and what stayed behind. Undo Import takes the songs out again, also after a restart. Songs you have changed since, or that are on a screen or in use, stay, and the report names them.
- **Undo for songs you import yourself.** After Import files (File › Import… on a Mac), the notice has Undo until you change something else. It takes the new songs out again, also from the playlist or library they went into. A song that is on the screens, was changed or is used elsewhere stays, and the notice says why. With two songs or more, the notice also has See Songs. When more than 30 songs go into a playlist at once, it has no Undo.
- **Long Bible passages.** A verse too long for one slide goes on over the next, split at the end of a sentence or at a comma where possible. Two languages stay side by side, and each slide names its own verses. A whole passage shown on one slide is split between its verses in the same way.
- **LED walls and other wide or tall screens.** Each screen on a display now has a Picture setting: Show the whole slide, or Fill the screen and keep the top, middle or bottom of the slide (left, middle or right on a tall screen). With Fill the screen, a background made as wide as the wall shows whole. We haven't tried it on a real wall yet.
- **A screen on only a part of a display.** For an LED wall that shows only a part of the picture it is sent, give that part's size and place in the screen's settings. The slides are drawn there without scaling, and the rest of the display is black.
- **A test picture for LED walls.** It helps you see whether anything is cut off at the edges, stretched or blurred, and whether every panel works. Turn it on for one screen in that screen's settings, or for every screen in Settings › Screens.
- **AirPlay sound.** On a Mac and on Linux, the sound of an iPhone, iPad or Mac now plays through SoftPresenter while its screen is on the audience's screens. AirPlay boxes you made earlier stay silent until you turn on Sound in the box's own tab.
- **AirPlay in the media bin.** On a Mac and on Linux, AirPlay can be a tile in the media bin, so a phone's screen can go behind the words or fill the screen without a slide of its own. The whole screen shows, upright or sideways, unless you choose Scale to Fill in the tile's menu.
- **Overlays for a stream.** SoftPresenter can serve web pages with a clear background for a streaming program's browser source: the words, the song's title, what is next, a timer, the message or a corner mark. Switch them on in Settings › Phone remote › Overlays.
- **Numbers from other programs on the screens.** A fundraiser's total, a name or a list of prayer needs can show in a text box, fill a progress bar or change a picture, and the screens follow as it changes. For now this is set up from the command line (`sp value`, `sp source`).
- **What is on screen, for other programs.** SoftPresenter can send it over OSC, keep it in a folder of text files or call a web address at each change. For now this is set up from the command line (`sp output`).
- **ATEM.** Settings › Integrations connects to a Blackmagic ATEM switcher and shows whether its keyer suits SoftPresenter's graphics and whether they are on air. SoftPresenter only reads the switcher until you allow an action, such as a cut or a macro. Each computer keeps its own ATEM and what is allowed on it.
- **Allen & Heath CQ mixer.** Settings › Integrations connects to the mixer and shows its mutes and levels. SoftPresenter changes only what you allow, and never sets a level above the ceiling you choose. With an ATEM connected too, microphones can follow the cameras. One that somebody has just muted or opened at the mixer is left alone. While SoftPresenter is connected, no other program can hold the mixer's control connection.
- **Stream Deck XL on Linux.** Plug it in and switch it on in Settings › Integrations. It shows Previous, Next, Clear, your props and your macros, with no other program. Other models haven't been tried.
- **Full control for an AI assistant.** Settings › AI assistants has a fourth choice, which also lets an assistant change songs, themes and screens. SoftPresenter then no longer asks you about each change to the screens, though the assistant's own app may. A deletion that can't be undone still waits until you press Allow in the notices, and so do the ATEM's stream, macros and stopping its recording. The choice stays on after a restart, and SoftPresenter says so. Stop assistants at the top of the window ends it at once.
- **Microphones and AI assistants.** Even with Full control, an AI assistant can't set which camera opens a microphone. A person sets that at the computer.
- **Show in Finder.** A song, a picture, a video or an audio track now has Show in Finder in its menu (Show in Folder on Windows and Linux). It opens the folder with the file selected. On some Linux computers only the folder opens. Changes to a song are saved first.
- **Start when this computer starts.** With this switch on, in Settings › About, SoftPresenter opens when you sign in to the computer. Each user account on the computer has its own switch.

### Better

- **A phone held sideways.** On the Remote Control page, a phone turned sideways used to get the computer's layout, with Prev and Next below the edge of the screen. It now keeps the phone view. The tabs, Prev and Next share one row along the bottom, and on Remote what is on screen sits beside the big Next key. Turning the phone keeps the tab you are on. Tablets are unchanged. Thanks to melvinbraun2009-hash on GitHub, who built it first.
- **Show Media on the Remote Control page.** The key that brings the media strip back now says Show Media.
- **More room for the slides in a small window.** The right column is narrower in a window less than 1440 points wide. In one less than 1100 wide or 700 high, the layer keys stand two in a row, and the lines under the preview stand one under another.
- **Names on the layer keys.** Where the right column is narrower, a name too long for its key shows its short form instead of being set very small.
- **Clear All stays in sight.** On a laptop with a low screen, the window draws a little smaller and the preview gives way first. Clear All and the six layer keys stay on screen, also while the video controls are open, which then scroll. The window no longer opens past the edge of a small display.
- **Finding a song by its words.** The find box takes the words in any order, also when a line breaks between them. It lists each song once, with a line of it, and puts the best match first. The filter of a library and the choice of a song for a playlist now look in the words too.
- **Two clicks for a Bible verse.** With Show a slide with set to A Double-Click in Settings › Keys, a verse on the Bible page now takes two clicks also while its passage is on the screens. Before, one click showed it. The first click puts a ring around the verse, and the second shows it, however slowly you click. One Click works as before.
- **Song packs during a service.** A pack's window opens by itself only when nothing has been on the screens for ten minutes and you aren't typing or in another window. Until then the pack waits in the notices, where Choose Songs… opens it.
- **Replacing songs from a song pack keeps a copy.** The songs as they were are first copied into a dated folder in the library, and a notice names it. A song that can't be copied isn't replaced, and the notice says which.
- **Adding many songs at once.** You can go on with Next and Clear while songs, a songbook or a song pack come in.
- **Adding a picture or video to a slide.** The window no longer waits while the file is copied. You can go on to another slide, and it still goes where you put it. A video that is still being copied or checked goes in by itself once it is ready. If it can't be played, a notice says that it wasn't added.
- **Song documents.** A .pro song keeps its groups' colours, except red, which in SoftPresenter means on screen. Further text boxes with words of their own come in too, each in its place, and SoftPresenter marks the slide Check. A text that stands on every slide is marked only on the first.
- **AirPlay boxes on a slide.** The graphics chip now works out their colours on the screens, so the processor has less to do.
- **Cameras that aren't allowed.** When the computer's privacy settings keep SoftPresenter from the camera, a notice and the camera's card say so. Open Camera Settings takes you there, and the picture comes by itself once it is allowed. A Mac may need SoftPresenter opened again first, and then there is a key for that.
- **Quitting while something is still being saved.** If you quit and the saving stands still, a notice names after about ten seconds the songs, themes and lists SoftPresenter is still waiting for. Changes you make meanwhile are saved too. If it is ended before that, the next start names them where it can, your own songs before those of an import.
- **The clock at the top of the window.** It now shows hours and minutes, without the seconds. Timers and the clocks on your screens are as before.
- **Large song libraries.** With thousands of songs, SoftPresenter looks less often for songs that another program has changed. It can take up to about ten seconds to notice one.
- **Colours of HD videos.** A video that doesn't say which colour standard it uses is now read by the HD standard from 720 lines up. This applies to videos SoftPresenter plays with FFmpeg. Their colours look slightly different from before.
- **Changes from a phone, `sp` or an assistant follow Live Edit.** With Live Edit off, a change to the words or objects of the slide on screen shows when the slide is next put up. With it on, it shows at once, as in the window.
- **More from the command line.** `sp` can now also add and delete a slide's objects, a theme's templates and stage layouts, and set what the keys do. `sp --dry-run` says what a command would do without doing it. `sp song import FILE.sppack --check` says what a song pack holds and brings in nothing, and `--without` leaves songs out.
- **Next and Previous that start nothing.** `sp next --going-on` and `sp previous --going-on` go on only while a slide is on screen. With none there, they do nothing and say so.
- **For programs.** A program can be paired to read only, and follow what is on screen over HTTP. The remote API guide says how.
- **Commands that work differently now.** If you have scripts or buttons, check these. `audio previous` starts the track again when it has played for more than three seconds. `timer set` with a new length keeps a running timer running. `message hide NAME` takes off only that message. `video mute` mutes what the SOUND key mutes. `screen add` without `on …` makes a screen that goes nowhere until you say where. A refused command used to exit with 1. It now exits with a number from 1 to 7 that says why, and docs/cli.md lists them.
- **Whole names in the media bin on a phone.** A long name now goes on over the next lines instead of being cut.

### Fixed

- **When the graphics chip drops out.** If its driver restarted, for example, nothing more was drawn until you started SoftPresenter again. Now it makes the graphics ready again by itself, and the window and the screens go on with what they showed. NDI keeps sending its last picture until then.
- **Clear.** Clearing the screens now takes the last slide off a screen that goes black even when the computer's graphics are failing. Before, that slide could stay on an audience screen until something else was shown.
- **Work from a second computer is kept.** If two computers share a library folder, one could save its playlists, media bin or settings over what the other had just saved. SoftPresenter now keeps the other version beside its own first, and a notice says where it is. The newest five copies always stay, and older ones are deleted after 30 days.
- **Typing while a phone or a command changes something.** When a phone, `sp` or an assistant changes something else, that no longer closes the editor, or drops the objects picked and the words being typed. A command that would delete the slide, prop, stage layout or theme you have open there, or the message, timer or macro you are naming, is refused, and says why.
- **A slide's menu stays on its slide.** If a phone or a command deleted a slide while another slide's menu was open, the menu could move to a different slide, and Delete took that one. It now stays on the slide you opened it on.
- **A new name goes to the right song.** If a phone or another program opened another song or playlist while you typed a song's title or a header's name, the name could go to the wrong one. It now stays with the one you were naming.
- **Typing a name that is taken away.** If a phone or another program deleted the header, audio track or picture you were naming, or opened another song while you typed a title, your next keys went to the show and could change the slide on the screens. Those keys now do nothing until you stop typing for a second, or for four seconds at most. Page Up, Page Down, Escape and the F keys always work.
- **Alt with another key leaves the screens alone.** On Windows and Linux, a key pressed with Alt held, such as Alt+Space or Alt with an arrow, no longer changes what is on the screens. Neither does an Alt+F4 that closes another program in front of SoftPresenter.
- **Edit Words keeps each slide's things with its words.** After a verse is put in, moved or taken out, the other slides keep their own pictures, notes, macros, hot keys and timing, and the slide on screen stays up.
- **Edit Words no longer drops slides without words.** Pictures and imported pages stay in the song, between the same slides.
- **Two verses put together in Edit Words.** The slide is on if either of them was, and a notice names what the second had that is left out, such as its picture or timing. Undo brings it back.
- **Next after a deleted slide.** When the slide on screen is deleted, Next goes on to the slide after it and no longer starts the song again.
- **Folders on a share.** When a share drops while SoftPresenter is reading a folder that a media playlist follows, the pictures it couldn't read stay in the playlist and the media bin.
- **A file added by a command, on Windows.** A picture or video added with `sp media add` could be in the media bin a second time when it was also added in the window. It is now one file, and takes its place in the media playlists that list it.
- **Filling a placeholder from a phone or a command.** The item you have open at the computer now stays open, so Next goes on from there. Before, the filled placeholder opened instead.
- **Lining up several boxes at once.** With several boxes picked, a click on the setting the first one had already, such as Centre, left the others as they were. It now sets every box picked, and so do Top, Middle and Bottom, the lists and the colours. A colour the first box had already on its outline, shadow or gradient goes only to the boxes that have one too. Words given a font, size or colour of their own in the other boxes keep it.
- **Spacing and gradient with several boxes picked.** The space after paragraphs, the baseline and the text colour's gradient changed only the first box. They now change every box picked.
- **Undo in the Theme Editor.** After two changes to the same box, such as Left and then Top, Undo could leave the last one in place. Each key of Align and each choice from a list is now a step of its own, and undoing a small size gives the box its least size back.
- **Undo keeps the words you typed.** If you moved a slide, typed on it and then changed another song, pressing Undo twice could take the typed words back along with the move. The words now stay.
- **Undo after taking a newer TimelyChurch playlist.** If you had changed a playlist and then took TimelyChurch's newer version, your own was gone. Undo now brings it back.
- **Undo after deleting a theme's version.** The playlist items that were set to show in that version now show in it again. Before, they stayed in the usual look.
- **Songs and themes that come back.** If you deleted a song or theme and then brought it back, as with a song pack, SoftPresenter could take its file for one changed by another program and not save it. It now saves it like any other.
- **Copies of a free songbook's song.** If you duplicated such a song and deleted the original, Install didn't bring the original back. It does now, and the copy is your own song.
- **The end of a video.** Skipping or dragging to the very end of a video could take it off the screens and say that it can't be played. It now stops on its last picture, and what you chose for its end is done. This was about videos that SoftPresenter plays with FFmpeg and that don't loop.
- **Moving the end point of a video that has ended.** The video no longer plays its last moment again, and what you chose for its end isn't done a second time.
- **A start point past the end of a video.** A video whose start point was after its last picture was said to be unplayable. It now plays from its beginning.
- **A double click on Clear All.** With the video controls open, the keys moved up when the video was taken off, so the second click could press something else. It now goes to Clear All.
- **Skipping in a video on a busy computer.** If the computer couldn't start FFmpeg at that moment, the video was taken off the screens. SoftPresenter now tries once more, with the last picture still up.
- **Videos keep their shape on a Mac.** Old camera and DVD videos whose pixels aren't square were drawn too narrow or too wide. They now have their own shape.
- **An announcement video that can't play.** A media playlist on the Announcements layer stayed on the video's first picture. It now goes on after eight seconds and says why the video can't play. The video plays again once its file has been put right.
- **Scaling on the Announcements layer.** Choosing Scale to Fill, Scale to Fit or Stretch to Fill now changes a picture or video that is up there at once. Before, you had to show it again. When a followed folder's new video takes over there, it has its own scaling.
- **A video replaced while another plays.** If the new file of a video on the screens can't be played, a notice and its tile now say so although another video is playing. Before, that waited until no video was playing.
- **Deleted pictures and videos in media playlists.** One you delete from the media bin now leaves its media playlists too. If its file was added again later, it could turn up in them by itself.
- **Clocks on a stage screen.** On a stage screen sent over NDI or DeckLink, clocks and timers stood still while the audience's screens faded. They now go on. The clock also no longer stands for a second when a video is taken off.
- **Counting down to midnight.** A timer that counts down to a time of day now counts over midnight. Started at 11:00 PM for 12:00 AM, it shows one hour; before, it stood at zero. Once its time has come, it stays at zero, or runs over, for 12 hours, or for 6 hours if the time is in the evening or at night. Then it counts down to the next day's. So a timer for 10:00 AM can be started from 10:00 PM the evening before; earlier than that, it shows zero.
- **Timers in a message made on the Remote Control page.** The hint there gave the wrong way to write one, {timer:Name}, and the screens showed it just as typed. It now says {Timer: Name}, and {Clock} for the time. If a message of yours has the old form, change it: the page's preview now shows it as the screens would.
- **Next, Previous and Clear on the Remote Control page.** A press on one of these keys could do nothing when the page changed before your finger lifted, most often with a slower press or a held key. Now the press counts.
- **Tapping a slide on the Remote Control page.** If the list was drawn again while your finger was on a slide, a different slide could go up. Now only the slide you pressed goes up. If it has moved or changed, nothing goes up and you tap again.
- **Enter with a slide picked on the Remote Control page.** If you picked a slide with a Command-click (Ctrl-click on Windows and Linux) and pressed Enter, the open item's first slide went up. Now the slide you picked goes up. With several picked, none does.
- **A slide marked on the Remote Control page.** If its song was changed at the computer, Enter could put up another slide than the one marked. Now nothing goes up, and you mark the slide again.
- **The list of slides on the Remote Control page.** After a verse went up, or when a song was changed at the computer, the list emptied for a moment and jumped to its top. A tap could then put up another slide than the one you meant. Now the list stays where it is. While a song is being read again, a tap on its slides does nothing.
- **Another song's words on the Remote Control page.** If the playlist changed, or you opened another one, while the page was still loading it, a song could stand there with the slides of another. A tap then put up other words than you saw. Each song now has its own.
- **All Songs on the Remote Control page.** When any song was changed at the computer, the page opened a different song in place of yours, and Enter showed that one. Your song now stays open.
- **Two people pressing the same key.** If somebody switched Audience, Stage, a message, a prop or a timer while you were pressing its key on the Remote Control page, your press switched it back. Now your press then does nothing.
- **English and Russian Bibles side by side.** Proverbs 13:14-25, 2 Corinthians 13:13-14, Psalm 90:1, Isaiah 64:1 and a few other verses stood beside the wrong verse of the Russian Synodal Bible, or beside none. Each now stands beside its own words, whichever Bible is first. Where two verses are one in the other Bible, its words no longer show twice on a slide.
- **Computers without a working graphics driver.** On Windows, Device Manager then shows "Microsoft Basic Display Adapter", and SoftPresenter draws with the processor. There, the old picture could stay on the screens for several seconds after a slide change or Clear All. Slide changes and Clear All now skip the transition there, which is quicker. With a video it can still take several seconds, so install the graphics driver before a service. Your transition setting stays, and other computers keep the transition as before.
- **Canva Sync with the window covered.** While Canva Sync made its video, SoftPresenter kept redrawing its window. If the window was covered or the computer's screen was locked, that kept the processor busy until the video was done. It now redraws only when something it shows changes.
- **Numbers far too large.** A song file with an impossibly long wait before the next slide, or an `sp audio seek` to an impossibly late time, could close SoftPresenter. The wait is now at most a day, and the command is refused.
- **NDI sources with sixteen sound channels.** SoftPresenter now plays the first two as left and right. Before, it mixed the first eight together, and the sound could be too quiet.
- **Sound on Linux.** Without a sound server, a sound card that was unplugged could stay silent for up to 30 seconds after you plugged it in again. SoftPresenter now looks for it sooner.
- **The "!" on a slide whose words don't fit.** The list of slides in the Edit view and the pictures in the Bible options now show it too, as the slide grid does.
- **Song packs that were only partly copied.** SoftPresenter now says that such a file was only partly copied. When you save a pack to a USB stick, it says "saved" only once the stick has it.
- **Videos and media playlists in song packs.** A video keeps its start, its end and what it does at the end. A media playlist keeps its times and the items you switched off. If the other computer already has the video, its own settings stay, and SoftPresenter says so.
- **Themes in song packs.** If only a song's theme was changed at home, SoftPresenter now says that the theme on this computer stays as it is.
- **Presentations with only pictures.** Of two with the same title, only the first came in when you imported them. Now both do.
- **Presentations with more than 300 slides.** The slides after the first 300 of a presentation file, a PDF or a folder of pictures were left out, and nothing said so. The notice now says how many came in, of how many.
- **Files that are far too large.** A presentation file or song file far larger than any real one is refused with a notice instead of keeping the computer busy. From a folder of very large song files, those there is no memory for are left out and named, and the rest come in. A list or settings file that is too large to read stays as it is, and the notice says what to do.
- **Songbook numbers in order.** Songs whose titles start with a number were listed 1, 10, 2. They are now listed 1, 2, 10 in the free songbooks' search, the library's A to Z order and the song report.
- **A songbook file that points to one in another folder.** If the songbook is still open in the program it belongs to, the import now says here too that its latest changes may be missing.
- **Songs sent in while SoftPresenter is closing.** Songs, slides or a song pack are now refused with the reason. Before, they seemed to be on their way and never came in.
- **A library's count.** The number beside a library no longer counts presentations whose files are gone. On the Remote Control page, a library you haven't opened yet shows its number instead of 0.
- **Update When I Quit.** If the computer shut down or SoftPresenter crashed before you quit it, your choice was forgotten. It is now kept: the next time SoftPresenter runs, it gets the version ready again and puts it in when you quit.
- **Settings files that can't be read for a moment.** If another program or the disk kept SoftPresenter from reading a settings file as it started, the file was put aside as damaged. It now stays where it is, and the next start reads it.
- **Remote Control stays on.** If the disk refused to save that you had switched Remote Control on, it could be off at the next start without a word. The notices now say so, and SoftPresenter tries again.
- **The port in Settings › Phone remote.** The number you are typing is no longer put back when a phone connects or leaves.
- **Clear keys and screen readers.** On a phone's Screen tab, a screen reader said only "Clear" for each key. It now says what the key clears.
- **`sp media next` and `sp media previous`.** They now pass over pictures and videos that can't be shown, instead of stopping at them.
- **Replies that name what couldn't be shown.** `sp macro run` names each step that did nothing. It and `sp media-playlist play` name a picture or video that couldn't be shown, and say why.

## 1.0.2 — 24 December 2026

SoftPresenter now checks each video you add and tells you of any this computer can't play, with the reason. AV1 videos play on more computers, and some MP4 and MOV videos that stayed black on a Mac now play. Adding many pictures no longer holds up the window.

### Better

- **Videos are checked as you add them.** One this computer can't play is named in a notice, with why and what to do, and its tile in the media bin is marked, for example "Can't play here". The file and its place in your playlists are kept, as another computer may play it. The videos you already have are checked too, while nothing is on the screens, so a notice may name an older one. While a video or an NDI source is on the screens, most checks of new ones wait until it is off. A tile can also say "No sound here", or "May stutter" for a video this computer has trouble with (on Windows, only once it has stuttered on the screens). Both can still be shown. When several can't play, one notice says how many, and each tile says why when you point at it.
- **Videos too heavy for the computer.** When a video stutters badly for about 20 seconds, or falls seconds behind its sound, a notice names it and says what to do, such as saving it at 1080p.
- **Adding many pictures to the media bin.** They are read in the background. Adding 30 used to stop the window for 1.4 seconds on an M1 iMac and 1.7 on a Windows PC, and Next waited too. Now you can go on working. `sp media add` answers once the pictures have been read, after 12 seconds at most, and says why one couldn't be added. If you show a picture before it has been read, the screens keep what they show until it is ready. A notice says so after 10 seconds, or if it can't be read. Meanwhile Next goes on with the words on the screens, and the picture still comes once it has been read.
- **AV1 videos on more computers.** AV1 videos now play on Macs and Windows PCs whose video hardware can't decode them, such as Intel Macs, Apple silicon before M3 and older PCs. SoftPresenter decodes them on the processor there. On older computers, such as Macs with two processor cores, 4K AV1 videos can stutter.
- **AV1 videos on Linux.** AV1 videos now play on Linux computers whose graphics chip can't decode them. SoftPresenter decodes them on the processor there. This is in the Linux package for Intel and AMD computers.
- **Videos in the editor.** Adding a video from the media bin to a slide no longer holds up the window while its file is read.
- **PNG pictures that are cut short.** On a Mac, a PNG file that ends too early, as when it wasn't copied whole, is now named in a notice, and its tile says "Looks cut off". The part that is there can still be shown. Once the whole file is there, SoftPresenter reads it again by itself. Other kinds, such as JPEG, aren't checked for this.
- **Anonymous reports say more about slow drawing.** They now include which step of drawing took longest and for how long, why pictures weren't shown, how many graphics cards of each kind there are, how pictures wait for the display, and how many screens filled a display or were in a window. Titles, words and file names are never sent. PRIVACY.md lists everything.

### Fixed

- **Videos that stayed black on a Mac.** The Mac's own player can't decode some MP4 and MOV videos. The screens stayed black, and nothing said why. SoftPresenter now plays these with the FFmpeg it comes with: VP9 in an MP4, HEVC in an MP4 marked "hev1", and DNxHR and FFV1 in a MOV, and on an Intel iMac 4:2:2 H.264 too.
- **Green 10-bit H.264 on an Intel Mac.** On the same iMac, which has an AMD graphics chip, 10-bit H.264 videos came out mostly green. They now show in their right colours.
- **Videos on a Mac that played without sound.** MP4 videos with MP3, MP2 or DTS sound, and MP4 and MOV videos with Vorbis sound, now play with their sound.
- **Upright videos.** A video filmed upright on a phone lay on its side on a Mac, and was squashed to the screen's shape on Windows and Linux. It now stands upright and keeps its shape. On Windows and Linux, a video whose pixels aren't square is no longer stretched either. On every system, a video you add from now on that is taller than it is wide is shown whole. To fill the screen with it, open its ⋯ menu and choose Scaling, then Scale to Fill. Videos already in your media bin that were filmed upright and have Scale to Fill, the usual setting, are now shown whole too, even if you chose it yourself, because the older version didn't save that difference. Choose it again to fill the screen, and that choice stays. The others keep the scaling they have.
- **A video could end too soon.** A video could go off the screens, or give way to the next item, before its end, for example when the graphics chip stopped decoding it partway through. It now plays on.
- **Looping videos no longer get stuck repeating their first part.** If the graphics chip stopped decoding a looping video partway through, SoftPresenter could play the part before that over and over. It now goes on from there on the processor.
- **Videos on Intel Macs.** A 1080p video at 60 pictures a second loses fewer pictures while SoftPresenter's window shows its preview. A 2015 iMac lost about half of them before.
- **Screens and a busy operator window.** On Windows, the audience's screens could stop for as long as the operator's window didn't answer. One cause of that is gone: they no longer wait as they tell the window about a new preview picture.
- **One late picture no longer ends all drawing.** On Windows, if the graphics took more than a second to hand over a window's next picture, SoftPresenter could stop drawing on every screen until it was started again. It now goes on drawing.
- **Resizing SoftPresenter's window on Windows.** While you drag the window's edge, SoftPresenter now waits and fits what is in the window to the new size once, when you stop. If you keep dragging, it does so every two seconds. Before, it could do so many times in one drag, and each time could hold the window up.
- **Memory on a Mac.** On a Mac with Apple silicon, SoftPresenter's memory kept growing while videos played. It now grows far less. On an older Mac (macOS 11.6), finished videos stayed in memory while nobody used the mouse or keyboard. They no longer do.
- **Sound follows Windows' sound output.** When you change the computer's sound output, or the one in use goes away, music and videos move to the new one. Before, they stayed on the old one.
- **Graphics memory for large pictures.** Large pictures on slides take less of it. On one Windows PC, showing eight 4K pictures one after another added 277 MB before and 85 MB now.
- **A cleared slide could stay on one screen.** If the computer was late in taking a screen's next picture just as the slide was cleared or changed, that screen could go on showing the old one until something else was shown. SoftPresenter now tries that screen again.
- **Broken pictures in a song pack.** A notice names the pictures that came with the songs and can't be read. They stay in the media bin, marked, with Locate… to choose another file.
- **Very large pictures.** SoftPresenter used to open a picture of any size, whatever memory that took. One that needs more than this computer can spare, or has more than 2,000 megapixels, is now refused, and a notice names a size that works. This is about huge scans and posters. Ordinary photos open as before.
- **Sound of videos that should be silent.** A video in a box on a slide that plays on only on the stage, after its slide has gone, is now silent. A muted announcement video stays muted when it starts again. A video in a stage layout stays silent when SoftPresenter has to play it with FFmpeg.
- **Fades over NDI or DeckLink.** With an audience screen that goes out only over NDI or DeckLink, and a stage screen open on a display, each fade kept one processor core fully busy. It no longer does.
- **Clearing on a phone.** On the phone page's Screen tab, a tap on the name of Slide, Media or Announcements no longer takes it off the screens. Only the Clear key beside it does, or Clear All.
- **Typing a name while a phone is in use.** If a phone or another program changed the list while you typed the name of a header, a placeholder, a playlist or a library, your next keys could go to the show, and Space could change the slide on the screens. The name you are typing now keeps the keyboard when the list changes.
- **A screen switched off on NDI or DeckLink.** With two or more screens on NDI or DeckLink and one of them switched off, the ones still on could go black, or the one switched off could go on sending the slides. Now it sends black and the others go on with the slides.
- **When the computer shuts down.** On Linux, if the system told SoftPresenter to stop, changes of the last moment could be lost. It now saves them and closes properly. If something could not be saved, the next start names it.
- **Videos on Windows after an update.** If the FFmpeg SoftPresenter plays videos with was in use while a newer one was put in, part of it could be deleted, and videos could stop working. The older one now stays until the newer can take its place.
- **Changes made outside SoftPresenter.** If another program changed a song or theme within a moment of SoftPresenter saving it, and the file stayed the same size, SoftPresenter could miss the change and save over it. It now notices.
- **Song files.** A picture or video a song names that is neither on this computer nor in your media bin or songs shows as missing, and the import names it.
- **Songbook files and song documents that take too much memory.** A file that would fill the computer's memory when it is found or imported is refused now, and SoftPresenter goes on running.
- **Long notices.** The open list of notices grows for a longer notice instead of cutting it off.
- **Turning anonymous reports off.** The answer to Turn off on the notice no longer says that nothing was sent, as a report could already have gone. `sp reports off` and `sp reports on` no longer answer "try again" when the choice was saved.
- **What a background job says.** A remote page or an AI assistant is told only whether a job started at the computer is done and whether it went well.
- **Late slides on Intel Macs.** On a 2015 iMac, a slide could come up about a second late when a clock or countdown in SoftPresenter's window had just changed. In our tests on that iMac, none did any more.

## 1.0.1 — 23 December 2026

On Windows, SoftPresenter shows at once that it is starting, and slow starts with many songs are much shorter. Clear All on a phone has moved away from Next, so a thumb can't hit it by mistake. Words you are typing in Edit Words are kept, even when the song is changed some other way or its songbook is removed. Next no longer gets stuck on a missing picture or video.

### Better

- **Songs and themes changed outside the app.** A song or theme changed, added or renamed in the library's folder, by hand or by a sync service, shows in SoftPresenter within about ten seconds. If the song is on screen, open in an editor or not saved yet, SoftPresenter asks first: Reload or Keep mine. A song whose file was deleted is never removed without asking.
- **Choosing songs.** The window no longer waits while a song's thumbnails are worked out.
- **Removing a free songbook.** You can remove a songbook while something is on screen, and the screens carry on while its songs are looked through. A song of it that is on a slide or the Announcements layer comes off when it goes, and the question says so first. Songs you changed stay as yours, now including those with words still being typed in Edit Words and those changed outside SoftPresenter.
- **Announcements that can't play say why.** When a macro or `sp` asks the Announcements layer to play a video input, SoftPresenter names it and says it can't play there. `sp playlist go` no longer says an announcement is playing when it was refused.
- **Long words on a phone.** On the Remote Control page on a phone, a long name on the Screen tab goes onto a second line, hyphenated, instead of being cut off, and names such as Nachrichten no longer run into the Clear key beside them.
- **Clear All on a phone.** On the Remote Control page on a phone, Clear All has moved from between Prev and Next to the top of the Screen tab, so a thumb aiming for Next can no longer empty the screens by mistake. Prev and Next share the bar under the tabs.
- **Audience and Stage ask before switching off on a phone.** On the Remote Control page on a phone, a tap on Audience or Stage asks before it switches those screens off, so a thumb that lands there by mistake no longer leaves the congregation looking at nothing. Switching them on again is one tap, and a keyboard's keys still switch at once.
- **Tap, not click, on a phone.** On the Remote Control page on a phone or a tablet, a picture or a media playlist opened in Service says "Tap to show it" (and "tap to play them round"), not "Click". A computer still says Click.
- **Clear keys that say Clear on a phone.** On the Remote Control page on a phone, Slide, Media and Announcements on the Screen tab are rows like Messages under them, each with a Clear key, instead of three keys that only lit up. One with nothing on screen is dimmed but can still be tapped. Thanks to melvinbraun2009-hash on GitHub for this and the four phone changes above.

### Fixed

- **Words typed in Edit Words.** If you close SoftPresenter with words typed in Edit Words, and the song was changed some other way meanwhile, the song keeps that change and your words go in a copy beside it: "Amazing Grace copy" beside "Amazing Grace". Before, one of the two was lost. Done with nothing typed changes nothing.
- **A Bible passage shown from a phone.** Showing a passage from a phone, a button, an assistant or `sp` no longer changes the view, the playlist, the passage on the Bible page, what is typed there or an open editor at the computer. Next and Previous go through the passage verse by verse. In the Service view, at the end of the passage or once it is cleared, Next starts the item open in the playlist. On 1.0.0 it stayed in a passage that isn't in the playlist, and went on to the item after one that is. A button that should stay in the reading can send the verse it wants, such as `bible John 3:17 --show`.
- **The window stays where you are.** When a phone, a button, an assistant or `sp` puts a song or a playlist's Bible passage on screen, itself or with a macro, the window keeps your playlist, open item, song, Bible page and editor. Next goes on from what is on screen. At the end of a song that isn't in the playlist, Next starts the item you have open, also with Continuous off. If you open another item meanwhile, a slide that goes on by itself doesn't take you off it. A macro you start in the window still opens its song. `menu EditView`, `menu NewSlide` and the other window commands therefore work on the song open in the window, not on the one `go` put on screen: a script or button that edits a song runs `select SONG` first.
- **Next finishes what a phone started.** With another item open at the computer, Next there used to start that item in the middle of a song or passage a phone had put on screen from the playlist. It now goes on to the next slide, also after the phone pressed Next or Previous in that song.
- **Next from a phone that is behind.** Pressing Next or Previous on a phone that is a moment behind (a slow connection, two phones at once, a connection just lost) goes on from what is on screen instead of starting the song just left again. When the page is opened on a phone with the screens clear, its first Next starts the same item as at the computer; after that, Next goes on from the item open on the phone.
- **Late taps from a phone.** When a phone's Wi-Fi goes silent, a tap can reach the computer up to a minute later. SoftPresenter now refuses one that is more than three seconds old, Clear too, and the page says that it came too late. After six seconds without an answer the page says that it is waiting and sends nothing more but Clear. If the page was open on a phone during this update, reload it once.
- **Disconnecting a phone on bad Wi-Fi.** A phone you disconnect at the computer while its network is silent now stays disconnected when it comes back within an hour. It used to connect again by itself. Loading the page again or Connect Again still connects it.
- **Next goes on from a picture.** With a picture, video or media playlist of the playlist opened and already on screen, Next and Previous put it on again at every press. Now the first Next puts it on, and the next one goes on: in the words on screen, or with none, to the next song or Bible passage when Continuous is on. If you clear or hide a song's words while the picture is up, for an instrumental, Next goes on in that song, also once a video has ended.
- **`sp next` names the picture on screen.** After Next or Previous with a picture, video or media playlist up and no words, `sp` and the phone page's reply said "Nothing is on screen." They now name what is up.
- **What a video does at its end.** A video set to go on to the next item is only taken off at its end while its own item is the open one, or once you've pressed Next to go on from it. The line under the preview said "Next:" and the video's own name; it now says how long the video is, and "then clears". The phone page says this in your language too.
- **Nothing opens over unfinished work.** `playlist go`, `song new`, `song import` and `bible REFERENCE` no longer replace a Bible reference you are typing. New and imported songs no longer open over an editor or words being typed either. The reply says so, and names the reference. A reference you have used, or left for a minute, holds nothing up.
- **A lined-up verse keeps its place.** Looking up a passage with `bible REFERENCE` no longer takes the place of a verse lined up for Enter.
- **Undo from a phone.** A deleted playlist or library put back from a phone or `sp` returns to its list without opening in the window.
- **`group` finds its letter in the song you name.** `group c in SONG` used to look in the song on screen.
- **`macro run` during a chain of slides.** When slides whose macros set each other going are stopped, a macro asked for at that moment is dropped with them. `sp` said it had run; it now says it didn't.
- **No stray dot under the preview.** With a slide on screen whose section has no name, such as an imported deck's, the line under the preview starts with the title, not with a dot.
- **Missing pictures and videos in a playlist.** Next goes past one that is missing while words are on screen. With no words on screen, or at the end of the song with Continuous off, it says why it can't be shown and leaves the screens as they are. Before, Next could stay stuck on it or put up something else, and `sp` and the phone page answered as if it were showing.
- **Deleted songs come off the Announcements layer.** Deleting a song that plays there now stops it, and the question before says so. It used to keep going round.
- **Undoing an import into All Presentations.** The imported songs come off the screens, and Next no longer brings them back. A song with words typed in Edit Words stays, and SoftPresenter says so.
- **An import undone and done again.** Undoing an import, doing it again and reading one of its songs again from its file straight away could delete that file, and the song was gone the next time SoftPresenter opened. The file now stays.
- **Songs changed outside SoftPresenter.** Reading a song again from its file no longer loses a change that wasn't saved yet. The change is saved first, or, if the file was changed too, SoftPresenter's version goes in the Not saved folder.
- **Quitting with a full disk.** When your last changes can't be saved anywhere, SoftPresenter stays open and says why. Quitting again within five minutes closes it without them.
- **Changes that couldn't be saved.** If saving fails, SoftPresenter says so and tries again. Before, it could lose a new TimelyChurch playlist or a song TimelyChurch had updated, let a device you had forgotten connect again, or switch Remote Control back on at the next start.
- **A Bible installed again.** Its new words show straight away. Sometimes the old ones stayed until SoftPresenter was opened again.
- **TimelyChurch playlists.** A new playlist you delete while other updates from TimelyChurch are waiting stays deleted. It used to come back.
- **Tidying the library.** If SoftPresenter quit while it was removing a songbook, some of its songs could stay in a hidden folder. The library's tidy now moves them to the Trash once they are a day old.
- **A start that never finished says so.** If SoftPresenter stopped before its window opened, the next start says so in a message, with where its log is and a key that opens that folder. Then it goes on starting, after 30 seconds even if nobody answers.
- **Software graphics when starts keep failing.** On Windows and Linux, after two starts in a row that ended before the window opened, SoftPresenter tries once without the graphics card, which is slower. The start after that uses the graphics card again; if that one ends early too, the next goes straight back to software graphics.
- **Windows shows at once that SoftPresenter is starting.** A small window with SoftPresenter's mark says "SoftPresenter is starting…" as soon as you open it, until SoftPresenter's own window is up.
- **Starting with many songs on Windows.** With 256 songs or more, SoftPresenter opens faster when the computer's virus protection hasn't checked the song files lately. On one PC with 10,000 songs, such a start took less than a second instead of 29. The first start with this version is as slow as before, and starts soon after one another were quick already.
- **Opening SoftPresenter twice during a slow start.** On Windows, a second click no longer tells you to end SoftPresenter in Task Manager while it is still starting. It says that it is still starting, and only names Task Manager after ten minutes.
- **A long wait for an OpenGL graphics driver no longer ends SoftPresenter.** If the screens' graphics wait too long for the driver while SoftPresenter starts, it tries them once more instead of closing.
- **Windows installer: when SoftPresenter is still open.** If there is no window to close, its message now says to wait a minute and choose Retry, and what to do if that doesn't help.
- **`sp` on Windows.** When SoftPresenter is too busy to take another command, or a command is too long, `sp` shows the reason. On Windows it could show "forcibly closed by the remote host" instead.
- **Anonymous reports stay off when you turn them off.** In 1.0.0, if you turned them off while a report was being sent and then quit, or if the choice couldn't be saved, reports could be on again the next time you opened SoftPresenter. The choice is now saved right away; if it can't be saved, SoftPresenter tells you and keeps trying. The update can't bring back a choice that 1.0.0 lost: if you turned reports off there, check once in Settings after updating that they are still off. If the file that holds your choice is damaged, reports are off until you turn them on. Resetting your anonymous id now also starts a new count of how long SoftPresenter has been running.
- **Reports name the exact build.** Anonymous reports and Report a Problem say the version Settings › About shows, and the commit it was made from.
- **Anonymous reports say when SoftPresenter stopped without quitting.** After a freeze ended with Force Quit, a crash or a power cut, the next start now sends what had been noted up to about the last minute. It also says whether SoftPresenter had crashed, was frozen or was still starting; often it can't tell which. Before, that was lost, and so on Windows was the report of a run of less than about a minute. None of this happens while reports are off. PRIVACY.md lists the small files kept on your computer for it.
- **A crash is reported even if SoftPresenter isn't opened again.** With anonymous reports on, a small part of SoftPresenter with no window waits beside it and sends a crash within seconds.
- **A covered window on Linux.** On some Linux desktops with Wayland, SoftPresenter could stop answering while its window or one of its screens was covered by another window. It now goes on. With OpenGL graphics it can still happen.

## 1.0.0 — 22 December 2026

Next on a phone always goes on from what is on screen. Deleting a song leaves your playlist open, and Update and Restart says what is on the screens and offers to clear them. On a Mac, a sleeping TV or display no longer freezes the window when a video or a track starts, and on older Windows PCs SoftPresenter no longer closes at the start.

### Better

- **Test builds stay with testers.** Check for Updates in version 1.0.0 tells you about finished versions only. A copy of a test build still hears about newer test builds, and moves on to the finished version when it is out.

### Fixed

- **Next from a phone, tablet or laptop goes on from what is on screen.** In a playlist, Remote Control's Next and Previous now move the song the audience sees, whoever put it there: with Continuous on, after connecting or reconnecting, after tapping a slide, and after the open song was taken out at the computer. Before, Next could go back to an earlier song or to the first one. After you switch to another playlist and clear the screen, Next starts that playlist's first song, not the old one's. A song you open on the page but haven't shown yet still comes next.
- **Clear All always takes the announcements off.** If `sp` or a macro asked for an announcement that couldn't be shown (a song with every slide switched off, or a missing picture) while another was playing, the one playing stayed on the screens and Clear All missed it. Now the one playing carries on as before, and Clear and Clear All take it off.
- **Deleting a song.** When you delete a song from the library while a playlist is open, the playlist stays open. It used to jump to a library. If no slide has been shown yet, the next song in the playlist opens. Once a slide has been shown, even if you cleared it, no other song opens, and Next goes on from that slide. If that slide was in the song you deleted, Next shows nothing until you open a song. The song also comes out of every playlist it was in, where its row used to stay behind. The question before deleting names that playlist, or says how many there are, and so does `sp song delete`.
- **New and imported songs.** Import Folder, `sp song new`, `sp song duplicate` and `sp song import` leave the open playlist open. They used to jump to a library, and could change what Next puts on the screens. With `--library`, a song that goes into a library other than the one listed no longer opens.
- **Videos with sound on a Mac.** A video with sound no longer freezes the window when the sound goes to a display or TV that is asleep. The video waits, and starts in step once the sound output answers. `sp video status` says when a video is waiting (`waiting_for_sound_output` in its data).
- **The Audio tab on a Mac.** Playing a track no longer freezes the window when the sound goes to a display or TV that is asleep. The track waits for the sound output, `sp audio status` says so, and it plays once the output starts.
- **Update and Restart with something on screen.** Update and Restart in Settings › About was greyed while anything was on screen, and could stay grey after the screens were cleared or switched off. Now it says what is up ("A picture is on screen.") and asks once when pressed: Clear and Restart clears the screens and restarts, Cancel leaves them. A double-click never answers the question. Updates and NDI's installer go by the same list of what is on screen, and a web page loaded ahead for the next slide no longer counts.
- **Installing NDI on Windows with something on screen.** Install NDI, Install Update and Download are no longer greyed while anything is on screen, since they only download. NDI's installer resets the computer's network settings, so it still never opens with something on screen, and Install asks to clear the screens first.
- **No crash at the start on older Windows PCs.** On a PC whose graphics are slow to get ready, SoftPresenter could close seconds after it opened. Now it waits for them, and its log notes any long wait.
- **Timers on the phone page after sleep.** After the computer slept, timers on the phone page and paired button panels were off by as long as it had slept, until SoftPresenter restarted. They now follow the computer's clock again.
- **Words typed in Edit Words are kept.** If you left Edit Words without Done and an update from TimelyChurch or the song catalog then changed that song, what you had typed was lost when SoftPresenter closed. Updates now leave the song alone until your words are done or cancelled.
- **Edit Words left open.** Quitting with Edit Words open and nothing typed in it no longer undoes a change made to the song since.
- **A box placed at an impossible number.** Typing something like `inf` as a box's place could lose the stage layouts or props at the next start. Such a number is no longer kept.
- **`sp` behind a silent program.** `sp` no longer waits behind a program that connected and said nothing.
- **Connecting too often.** A device refused for connecting too often is told when to try again.

## 0.9.0-dev.39 — 18 December 2026 (development build)

Opening SoftPresenter on a Mac no longer brings up the Keychain's password window, and on Linux the sound comes back by itself after SoftPresenter is held up.

### Better

- **No Keychain password window when SoftPresenter opens on a Mac.** Sign-ins saved by the unsigned builds before dev.37 trust only those builds, so macOS asked for the Mac's password at every start until someone chose Always Allow. Now SoftPresenter never brings up macOS's question by itself: if macOS won't let it read a sign-in, Notices says so, and the question comes only after you press something, such as Try Again. Once a sign-in can be read, SoftPresenter keeps it in a Keychain item of its own, which later builds read without asking. If you go back to an older build, you may have to pair TimelyChurch again.

### Fixed

- **The first open after an update on macOS 11.** After an update put in at quit, macOS 11 could refuse to open SoftPresenter the first time. The updater now registers the new copy with macOS.
- **Sound on Linux after a hold-up.** When SoftPresenter was held up for a moment, on a busy computer for example, the sound card could run dry. From then on nothing was heard, and the sound thread took a whole processor core. The sound output is now opened again by itself, and a playing video's sound is back in step with its pictures.
- **VoxLive's Disconnect on a Mac.** If macOS won't let SoftPresenter remove the key, Disconnect says so and keeps the connection, instead of looking disconnected with the key still saved.

## 0.9.0-dev.38 — 17 December 2026 (development build)

Copies from GitHub's releases can now update themselves, checking every download before it goes in. A Mac copy offers to move itself into Applications, and on a Mac only NDI's own library is ever opened.

### New

- **SoftPresenter updates itself.** A copy from GitHub's releases (a Mac app in Applications, or a Windows program in a folder you can write to) downloads a newer version and puts it in only after you choose Update When I Quit in Settings › About: at the next quit, or at once with Update and Restart. Nothing goes in while anything is on the screens. Development builds keep their own updater.
- **Each update is checked before it goes in.** A release carries a manifest signed with SoftPresenter's release key. The app checks that signature, the download's size and SHA-256, the system's own signature (on a Mac the Developer ID and Apple's notarization; on Windows every program and library, with revocation checked), and that the build is the version its release names. If a check fails, nothing changes and the app says why.
- **A check once a day.** A copy from GitHub's releases asks once a day whether a newer version is out, never while anything is on the screens. "Check once a day" in Settings › About turns it off. A check sends only "SoftPresenter/<version>".
- **Copies that can't update themselves say why.** A Mac copy on its disk image or in Downloads, a copy in a folder you can't write to, the Linux package (updated through the system's updates, or with its updates turned off) and a build from source are offered the release's page, with the reason.
- **Move to Applications.** Started from a disk image, Downloads or elsewhere, SoftPresenter on a Mac offers to move itself into the Applications folder, replacing an older copy, then ejects the disk image and puts the download in the Trash. Only a copy signed by SoftPresenter and notarized is moved.

### Better

- **Linux web boxes on newer libraries.** Web boxes on Linux use gtk 0.19 and webkit2gtk 3.1, on glib 0.22, with the same system libraries as before. The older glib had an unsound function (RUSTSEC-2024-0429) that nothing in SoftPresenter called.

### Fixed

- **NDI on a Mac.** SoftPresenter opens an NDI runtime only if it carries NDI's own signature, wherever it is, so another program can't put its own library in NDI's place.
- **Going back a version keeps your settings.** An older version used to leave out of the settings whatever it didn't know when it saved them, so going forward again lost them. From this build on, SoftPresenter notes its version in the library, and a build that opens a library a newer one used last first copies the settings files, as they are, into "Settings from SoftPresenter" and that version's number, in the library. Notices says so once.

## 0.9.0-dev.37 — 16 December 2026 (development build)

SoftPresenter is now signed on the Mac and on Windows, looping videos keep their sound in step on every pass, Linux decodes videos on the graphics chip, and the libraries underneath are brought up to date.

### New

- **Signed and notarized on the Mac.** SoftPresenter is signed with the project's Developer ID and checked by Apple, so macOS opens a downloaded copy without warning that it can't check the developer. Because the signature changes, after this update macOS asks once more before SoftPresenter can read each saved sign-in (choose Always Allow), and may ask again for the camera, Keynote or PowerPoint, and the local network.
- **Signed on Windows.** SoftPresenter.exe is signed and timestamped, so Windows shows its publisher instead of "Unknown Publisher".
- **NDI installs by itself on macOS 11 and 12.** NDI 6 needs macOS 13, so on those Macs SoftPresenter fetches NDI 5.6.1 (419 MB, checked against a fixed size and checksum) and keeps only what it runs, with no window or password. The download starts when NDI is needed: for an NDI screen, an NDI source on screen or in the media strip, or the Add Video Input window. A media strip holding only a camera doesn't start it. Show on an NDI source meanwhile says "Getting NDI ready…" and puts it on screen once NDI is in.

### Better

- **Linux decodes videos on the graphics chip.** SoftPresenter's FFmpeg for Linux has the VA-API and NVIDIA decoders. Above 1080p and for AV1, the chip that draws the screens decodes, and when it can't, the processor takes over from the same point. On the test machine, a 4K video took about half the processor time. A chip that fails once, for example when it runs short of memory, is tried again for the next video. Above 1080p, FFmpeg uses fewer threads when playing from the start, which cuts a 4K video's memory by about a third.
- **One notice for saved sign-ins.** When macOS keeps SoftPresenter from reading its saved sign-ins, Notices shows one amber entry naming them all, with one Try Again key. If the menu-bar display is an audience screen and something is on it, Try Again asks nothing and says to clear the screens first, so macOS's question never shows to the room.
- **Post-quantum key exchange.** Remote Control's connections use post-quantum key exchange (X25519MLKEM768) with browsers that offer it.
- **Up to date underneath.** Rust 1.100.1, egui 0.38.1, Vello 0.12.1 and Parley 0.14, and most other libraries at their newest compatible versions. Three are replaced: moving to the Trash uses each system's own call (the trash library was archived on 13 December), dates and times use jiff instead of chrono, and encryption uses aws-lc-rs instead of ring.
- **Remote Control for programs.** A command can say which state it relied on, and is refused if that changed. A command the window confirms comes back as the window's question, and the answer holds for that item only. Undo and Redo from a page share the computer's history and say whose change they take back ([docs/remote-api.md](docs/remote-api.md)).

### Fixed

- **A looping video's sound stays with its pictures on every pass.** Before, a video played through FFmpeg (on Windows and Linux, and MKV or WebM on the Mac) moved a few milliseconds against its pictures on every pass: 0.6 s after ten minutes of a 10-second loop. MKV and WebM videos also keep their first moment of sound, which had put the sound 20 to 23 ms ahead. On the test iMac, an MKV video's sound stayed within 11 ms of its pictures over 49 loops. If a pass's sound can't start, the video plays silence until it can. A short loop reuses its first pass's sound, which saved about a third of a processor core on the test PC.
- **The camera search no longer holds on to memory.** On a Mac it looks for cameras once a second while video inputs are looked for, and each look kept 1 to 2 KB: 4 to 7 MB an hour.

## 0.9.0-dev.36 — 15 December 2026 (development build)

Cameras and capture cards come in as video inputs, web boxes come to Windows and Linux, videos take less of the processor, and the Remote Control page takes the new look, with a view of its own on a phone.

### New

- **Cameras and capture cards as video inputs.** Add Video Input lists the cameras and capture cards on this computer beside the NDI sources, on the Mac and Windows, and one you add plays behind the words like a video. A camera opens only while something shows it, and Notices says plainly when one can't open. Its sound isn't brought in yet.
- **Web boxes on Windows and Linux.** A web page box on a slide now shows its page on Windows, with Microsoft's WebView2 (part of Windows 11), and on Linux, with the system's WebKitGTK. Its sound plays on this computer's speakers, as on the Mac.
- **AI assistants set screens up.** With your yes each time, an AI assistant can rename a screen, set an NDI or DeckLink output's frame rate and format, and switch a screen off; it can read each NDI output's and source's frame rate, size, receivers and dropped pictures.
- **The new Remote Control page.** The page takes the main window's new look, with a Messages card for the screens and the stage and the video controls under the preview. On a phone it has a view of its own: Remote, Service and Screen over Prev, Clear All and Next. The phone view is a first version.

### Better

- **4K videos take far less of the processor on Windows.** The graphics chip shrinks them to the screen's size. On a test PC with Intel graphics, an H.264 4K video went from about one and a half processor cores to under half of one.
- **Videos in slide boxes and on Announcements take less of the processor.** Their colours are worked out on the graphics chip, as for the video behind the words. On the same PC, a video in a box went from about one core to under half of one.
- **Videos on Linux go straight to the graphics chip.** FFmpeg hands each picture over as it decodes it, without the processor rearranging it first.
- **Web page notices.** When web pages can't be shown, Notices says why once, in the app's language, on Windows and Linux, and a web box's settings say what a page can't do.
- **Key glow and shadows.** A lit key's glow and a layer key's shadow fade the way the design draws them.
- **Wrong passwords stay in Notices.** Wrong Remote Control passwords no longer show in red in the main window's top bar; Notices says so, as before.
- **`sp status` shows the stage message.** While a message is on the stage screen, `status` names it, and `messages --json` says which message is the quick one.

### Fixed

- **Escape takes the slide off in the Like SoftProjector key layout.** It used to hide only the words, leaving the slide up. F4 still brings it back, and Hide the Words can still be put on any key in Settings › Keys.
- **Outside web pages kept off this computer.** A web page from the internet in a web box can no longer send requests to this computer or the local network (OBS, Companion or Home Assistant, say). Pages the app opens on this computer still work.
- **Video slides on Windows.** Going to a slide with a video no longer holds the window for about half a second.
- **Quitting on slow graphics.** On a computer without a graphics driver, Quit answers at once while a screen's window is still being set up.
- **Phone preview on slow graphics.** On a computer without a graphics driver, the phone pages' live preview no longer stays on the previous picture.
- **`sp audio play` says what happened.** When another track or Stop comes while a track is still opening, the reply says so instead of "Playing".
- **Presentations without slides.** A presentation saved with no slides opens as an empty one, instead of being marked as can't be read at every start.
- **`sp remote` lists the pages connected.** Each page connected to Remote Control is listed with the number `sp remote disconnect` takes.

## 0.9.0-dev.35 — 13 December 2026 (development build)

The main window takes the new look and its own typefaces, the playing video gets controls under the preview, and video inputs from NDI go in the media bin.

### New

- **Video inputs from NDI.** The Add Video Input tile at the end of the media strip opens a window with every NDI source on the network, each with its live picture; a click on one adds it to the media. A click on its tile shows it behind the words like a video, it can go in a media playlist, and its sound plays unless the item is muted. While one is on screen, the preview has a sound meter for each channel, its Sound key, and a Stats box with the picture's size and rate, the pictures received and dropped, and the sound's channels and rate.
- **A song report for CCLI.** File › Song Report… on a Mac, or Settings › Slides › Song Report on Windows and Linux, saves which songs were shown in a date range, with their CCLI numbers and how many times each was used (once for each playlist item a day), ready for CCLI reporting.
- **OpenLyrics songs.** Song files in the open OpenLyrics format (.xml) import like other song files, with their sections, order, authors, CCLI number and a second language.
- **A backdrop instead of black.** One picture can stand where the audience screens would be black: choose it in Settings › Screens, or with Use as Backdrop in a picture's ⋯ menu. Clear All comes back to it, and keyed outputs and stage screens never show it.
- **NDI over Wi-Fi.** When NDI goes over Wi-Fi, or may because Wi-Fi is on beside a wired network, a notice says it can make NDI video jittery and what keeps it steady.
- **Put playlists and libraries in order.** Drag a playlist or a library up or down in the left column, as songs in a playlist are dragged; the order is kept, and is the same on the phone page.

### Better

- **The new look.** The top bar and the right column take the new dashboard look: keys with lamps, and cards whose settings fold out in place, in Timers, Messages, Stage, Props, Macros, Audio and Translation. Settings opens inside the main window, with Screens as one of its pages.
- **The same letters on every computer.** The window is set in two typefaces built into the app, Inter and JetBrains Mono, so a Mac, Windows and Linux draw the same words at the same width, weight and height in a key. A letter neither has (Hebrew or Arabic, say) still comes from the computer's own font, and the Bible page's book typeface is still the computer's own.
- **The playing video's controls.** Under the preview: play/pause, where the video is, time left (amber in the last 30 seconds, orange in the last 10) and Sound. CONTROLS opens the rest: what happens at the end (stop, clear, loop, next; in a media playlist, the playlist decides), jumps, how loud videos play, and where the video starts and ends, kept with the video. Settings › Sound has the same level.
- **The readout under the preview.** With a picture, a video or a media playlist on screen and no slide, it names what is on and shows a video's time left and what it does at the end. It no longer says "No slide on screen" then, or shows "Next:" when nothing is waiting. The "Next:" line stands beside the slide's number, under its name.
- **One row over the media.** The bar under the slides is gone. Its keys are now in one row at the top of the media panel: All Media (choose a media playlist, play it, rename it), Hide, undo, redo, Transitions (how slides and media go on, and what Next does at a song's end) and View (pictures, words or a table, in three sizes). An Add tile follows the last picture, a video's tile shows whether it loops, and a tile's menu is grouped under three headings, with At the End for a video.
- **Media dragged into a song.** A picture or video carried over a song's slides shows one bar where the new slide will stand, or a ring on the slide it will go behind. The slide that lands is ringed for a moment. A picture's slide is labelled with the file's name, as a video's is.
- **Slides' lamps and the list's marks.** Each slide in the grid has a lamp lit in its group's colour, red while the slide is on screen. A playlist's rows have redrawn marks for a video, a picture, a media playlist, a Bible passage and an empty place.
- **One Import, and it goes where you are.** The Import files key (File › Import… on a Mac) opens the file chooser straight away and brings in songs, PDFs, presentations, pictures and videos, each its own way, without asking first; what you import goes into the playlist or library you're in (in a playlist, after the item that's open), and the left column stays where it is. A song pack still makes its own playlist.
- **Find a song by its number.** Typing a hymn number (the number a song's title starts with) lists that song first, then the songs whose numbers begin with it, in number order, then the other matches. Thanks to lillianaleksandra on GitHub, who built it in her own copy first.
- **Time left in a media playlist.** In a playing media playlist's view, the item on screen counts down how long it has left before the playlist moves on; the phone page and sp status show it too.
- **New Presentation.** The window takes the dashboard look. Its Theme menu has Blank first: plain black, with no background, picture or theme boxes, and it stays plain when the main theme changes. Blank slides starts with one empty slide ready to lay out. While the window is open, the page behind it is dimmed and takes no clicks.
- **Lighter when nothing changes.** The window redraws and wakes far less often while the show sits still.
- **Slide changes over a video.** A Dissolve or Fade from one slide to the next over a playing video blends the two slides over the video; the words are not drawn again at each step. On an Intel iMac these fades went from about 22 pictures a second to 60.
- **The preview over a video.** The preview beside the slides draws a slide over a playing video once and lays it over each picture of the video, as the screens already did. On an Intel iMac, showing words over a video took 26 % of a processor core, down from 58 %.
- **Faster start with a large library.** Songs are read several at a time, and each file is checked once. On a test PC, 10,000 songs were read in 0.2 seconds, down from 0.7.
- **Videos start sooner.** A video the media bin has already listed starts without being examined again. On a test PC its first picture came in 129–199 ms where it took 175–248 ms.
- **A video's sound starts with its picture.** When a video is slow to start, its sound waits for the first picture (up to 2 seconds), so the two begin together.
- **Starting on Windows.** The main window appears with its first picture, already in front, instead of standing empty while the app gets ready.
- **Less memory with built-in graphics on Windows.** On a test PC whose graphics are part of the processor, the app used 360–390 MB with a video playing, where it used about 420.
- **In the background on Windows.** SoftPresenter asks Windows not to slow it down while another program is in front.
- **Commands that wait finish sooner.** A command that waits for a job (`--wait`, `update check`, `songs find`, installing a Bible) checks on it 25 ms after the reply, not half a second later.
- **DeckLink outputs say why.** When a DeckLink output isn't going out, at start or later, a notice says why (Desktop Video missing or too old, no DeckLink device seen, the chosen device missing or in use by another program, or a profile, format or keying it can't do) and what to do, and another says when it goes out again.
- **Book suggestions in your Bibles' languages.** Typing a book on the Bible page suggests names only in the languages of the Bibles in use and the language the page reads in, not in every language SoftPresenter knows.
- **Add songs keys.** Import Folder and Free Songbooks at the end of the list of playlists and libraries are now two clear keys under ADD SONGS, each saying what it does.
- **More Quick Help.** With ? on, the clock in the top bar and the editor's alignment keys say what they do.

### Fixed

- **VoxLive's live display in song packs.** A song or theme exported in a pack leaves out a VoxLive live display box, whose address can start paid captions, and the export says so; the log never holds that address either.
- **The Shows row in Settings › Screens.** When the window is narrow, its ticks wrap to a second line instead of being cut off.
- **The time on a timer's card.** Turning Runs over on or off no longer changes its width.
- **Stage preview.** With a stage screen on, the Stage picture in the Program preview showed a video from the audience screen as a still picture; now it plays, as it does on the stage screen.
- **Preview with the audience screens off.** With Audience off, a playing video stood still or went black in the Program preview; now it keeps playing there while the screens stay black.
- **Quick Help at once.** With ? on, pointing at something showed what it does only after half a second, and after a click sometimes not until the pointer moved again; now it shows as soon as the pointer is on it.
- **What a program paired to run the show can change.** A program paired with the Buttons role is refused `video loop` and muting an NDI item on screen, because both are now kept with the item; it can still play, pause, jump in and mute a video.
- **VoxLive's screens over the network.** `voxlive screens` from the phone page or a paired program no longer includes each screen's id.
- **Song and slide files that are slow to read.** A song file or a presentation's slide with more than 64 attributes on one tag, or with too many namespace declarations, is refused before it is read, because the time to read such a file grows much faster than its size.
- **The SLIDE key while the words are hidden.** While a slide's words are hidden (Esc, with Settings › Keys set to Like SoftProjector), the SLIDE key is dark, since the audience sees no words. Show Again lights it again, and a click on it still clears the slide.
- **Videos starting on PCs with built-in graphics.** The first picture of a video could freeze the screens and the window for up to a second. In 19 test runs on such a PC it didn't happen.
- **Playing audio from a phone, a script or an assistant.** The window no longer freezes for up to five seconds while the track opens.
- **A verse past the end of its chapter.** On the Bible page, a verse typed past the end of its chapter (Psalm 20:11, where Psalm 20 has 9 verses) opened a verse of the next psalm when the first Bible numbers the psalms differently; it now opens the chapter's last verse and says how many verses the chapter has.
- **Playlist titles follow their songs.** A song in a playlist kept the title it had when it was added, so a song renamed or repaired in the library (such as a Russian title garbled by an old import) still showed the old title there; it now shows the song's title.
- **Apostrophes in pasted lyrics.** Lyrics pasted from a web page, an email or a message could show HTML codes on the slides ("you&#39;re" for "you're"); SoftPresenter now turns them into the characters they stand for when lyrics are pasted, typed into a new song or imported, and repairs songs already saved with them.
- **Smooth shadows.** A box's or shape's shadow with a large blur showed as hard bands; boxes now get a true blur and other shapes a fine, smooth one, and the shadow of words fades evenly.
- **Looping turned on while a video plays.** A video set to loop while it was playing held its last picture at its end, for seconds on a long video, while the time said it had started again, and then went on from the middle; it now goes round from its beginning, and a video whose sound is longer than its pictures goes round with both together.

## 0.9.0-dev.34 — 9 December 2026 (development build)

TimelyChurch connects with a pairing code, and every editor has the same settings.

### New

- **TimelyChurch for every church.** Settings › Integrations › TimelyChurch now asks only for the pairing code an administrator makes in TimelyChurch under Worship › Setlists › Devices, with TimelyChurch's address built in, for churches on its Growth or Pro plan.
- **A stage timer's Format.** A stage layout's Timer has the Format menu a timer text box has; Automatic shows 25:00, not 00:25:00.
- **Sharp or round corners.** A rectangle's Shape tab has a Corners slider, from 0% (sharp) to 100% (fully round ends).
- **Show For on videos.** In a media playlist, a video can be given a time, after which the playlist goes on to the next item, or at the video's end if that comes first.
- **New Presentation.** Command-N (Ctrl-N on Windows and Linux) opens New Presentation, where you name it and start from words, a blank slide, or pictures, a PDF or a presentation file. The app now calls them all presentations, with songs as one kind. The library lists All Presentations, a library holding both can show only Songs or Other, and the find box marks each result SONG or SLIDES.
- **The same song twice in a playlist.** A song or Bible passage can go into a playlist again, where it is sung or read again later in the service, and each copy runs from its own place.
- **Back to stage look.** A clock, timer or other item added to a stage layout starts with its look from the built-in layouts (the clock on the right, a timer green), and its More menu's Back to stage look puts that look back, as a slide's box has Back to theme.

### Better

- **TimelyChurch's speed limit.** When TimelyChurch asks SoftPresenter to slow down, SoftPresenter asks it nothing more, Check Now included, until the time it gave is up.
- **Pairing codes checked first.** A TimelyChurch pairing code that isn't 8 to 12 characters is refused before it is sent, so a typing slip doesn't use up one of TimelyChurch's five wrong tries an hour.
- **TimelyChurch keeps its connection.** When TimelyChurch briefly doesn't recognise the computer, or the keyring is locked at start, SoftPresenter pauses and tries again instead of dropping the connection and needing a new pairing code.
- **TimelyChurch settings are clearer.** A playlist waiting for its song says so in its row, a pairing code of the wrong length stays in its field with Connect greyed, and after Deny on the Mac's Keychain question the page says to press Check Now and choose Always Allow.
- **Shapes are easier to find.** Add › Shape shows a small picture of each shape beside its name, with the plain rectangle first.
- **An Add tile in the media bin.** After the last picture or video in All Media, a dashed Add tile the size of a picture opens the file window, and takes files dropped on it.
- **Auto-start is a switch.** In the editor, a timer box's Auto-start is now a green switch you can see is on or off.
- **Play is in the media playlist's own view.** A media playlist now shows Play and how long each picture stays, right above its pictures, and each picture says its time while the playlist plays.
- **Videos slow to start.** On a Mac, the notice that a video hasn't started now says macOS may be asking to open its folder, and SoftPresenter does less work while it waits.
- **Hidden window on Linux.** A window the desktop isn't showing no longer makes `sp`, the phone remote and the keys wait a second, or fills the log.
- **Screens recover from a fault.** If the part of SoftPresenter that draws the screens, NDI and DeckLink hits an error, it starts again by itself and draws what was on screen again; if that brings the error back at once, the slide, media, announcement, props and message are taken off with a notice. The outputs never go dark: if errors keep coming with nothing on screen, they keep their last picture until SoftPresenter is restarted.
- **The Theme Editor shows what each box holds.** Each text box in a template has a small tag naming the words it holds, a line under the slide warns when songs would go on screen without their main words, and Real song shows a song from your library as the screens will draw it.
- **TimelyChurch pairing code.** The pairing code is typed into boxes laid out like the code (four, a dash, four); letters turn to capitals and a pasted code fills every box. Filling the last box connects without pressing Connect, once for each code, so a code TimelyChurch refused doesn't use up another of its five wrong tries an hour when typed again; a longer code still needs Connect or Return.
- **Clocks.** A clock has the same settings wherever it is (on a slide, a theme, a prop or the stage): 12-hour, 24-hour or the computer's choice, with or without seconds.
- **Songs in two languages.** Songs written in two languages (English with Russian or Ukrainian, either way round) import with each slide's translation on the same slide. Import as written brings a song in with its languages as the file has them. In every text import, a chorus written out again comes in once, sung in the order written.
- **The same settings in every editor.** Linked text (the clock, timers, notes, the next slide, the song title and the rest) is added the same way and has the same settings in the slide, prop, theme and stage editors.
- **Outline, gradient and corners match everywhere.** A shape's outline and a fill's gradient have the same controls in every editor, and a screen picture on a stage layout has the same Corners slider as a rectangle.
- **The top bar's timer.** With several timers running, a click on the top bar's timer shows the next one running, in the Timers tab's order.
- **The clock in messages.** {Clock} in a message shows the time the way the computer's clock is set, 12-hour or 24-hour.

### Fixed

- **Lower thirds with a box of your own.** A song template whose only box was one you added, even one named Main, drew a song's translation over the main words; the main words now go in that box and the translation is left off that screen. With such a template a Bible passage shows only its first translation, without its reference; Not shown with this template › Add a Box brings each back.
- **Timers show only their time.** A stage layout's timer read "Sermon  00:24:10" and a box showing a timer read "[Timer: Countdown]" in the slides' pictures; both now show the time alone (in a picture, the time the timer starts from, such as 05:00).
- **Video over NDI.** A video behind the words at about half an NDI screen's rate (30 a second at 59.94 or 60, 25 or 24 at 50) no longer moves unevenly.
- **A quick find box on a big library.** Typing in the find box lagged a fifth of a second a key on a library of about 10,000 songs; the library is now searched beside the window, so typing stays quick, the results stay in sight while it searches, and Return opens the result that was highlighted.
- **Countdown to a time of day.** Its time is typed and shown the way the computer's clock is set, 12-hour or 24-hour. It now counts only while it runs, like the other timers, so press Start before the service; stopped, it holds still on its card, the stage, the slides and messages alike.
- **Timers on the phone page.** A box showing a timer shows its time alone there too, not the timer's name.
- **VoxLive's saved key.** If you said No when the computer asked to use VoxLive's saved key, VoxLive just showed "Not connected"; now Settings and the notices say the key couldn't be read, and Try Again reads it again.
- **NDI after an update.** On Linux, NDI installed by an earlier version is used again.
- **Starting with a big song library.** Each song file is read once at start, not twice, so a big library starts faster.
- **Web pages on props.** A web page box on a prop shows on the screens; before, its page closed once the prop was out of the editor.
- **VoxLive's paid live display address.** sp and the phone no longer give the address of a VoxLive live display when they read a slide or a stage layout; they name the display and its host instead.
- **Linked text in announcements.** An announcement shows the time, the date, a timer or the stage message its boxes are linked to; it showed "[Timer]" or "[Timer: name]".

## 0.9.0-dev.33 — 7 December 2026 (development build)

Stage screens show the words you choose, and slides start timers and macros.

### New

- **Which words the stage shows.** Current Slide and Next Slide on a stage layout can show only a song's main language or only its translation, and only a Bible passage's main translation, set separately for songs and for the Bible. Words in two languages now show as two blocks, the main words above, instead of run together.
- **Macros and timers on slides.** Drag a macro's card from the Macros tab onto a slide and the slide runs that macro each time it goes on screen; drag a timer's card there and the slide starts that timer. In the editor, a text box that shows a timer has an Auto-start key that does the same; a finished timer starts again from the top only when you put the slide on yourself (Go to Next leaves it at zero), a stopped one goes on from where it stopped, and nothing starts on the Announcements layer.
- **Timer formats.** A text box that shows a timer has a Format menu, which chooses the parts of the time it shows, such as minutes and seconds only. Automatic, which every box starts with, shows hours only when there are any, so a 30-minute countdown reads 30:00 instead of 00:30:00.
- **Loops with items turned off, and a time for each picture.** In a media playlist's own view, Turn Off in an item's menu keeps the item in the playlist but out of the loop, and Show For gives a picture a time of its own. Each Picture, in the menu beside MEDIA, sets the time for all the playlist's pictures, on the media layer and the Announcements layer alike.
- **Pictures and videos into a song.** Drag pictures or videos from Media between a song's slides and each becomes a slide of its own, in Media's order. Dropped on a song's row or its bar, they go at its end, and in the words and table views a picture dropped on a slide now goes behind its words, where before nothing happened.
- **A Blank template, and a text box's own background.** Blank, first in the list when you choose a template for a slide, adds no boxes and no background, for slides you lay out yourself. A text box's own Behind colour or gradient now shows in place of its template box's background, and clearing it brings the template's back.
- **Command-D duplicates slides and songs.** Command-D (Ctrl-D on Windows and Linux) copies the slides you picked, just after them, or the open song, as Duplicate in their menus does. A song picked in a playlist gets its copy just after it, in the same order and look; if that song is on screen, it stays open, so the next slide still comes from it. In the editor, with an object picked, it still copies the object.
- **A picture's own file name, and another file in its place.** The Picture and Video tabs show the name of the file you added, instead of the code it was stored under, and a click on the name chooses another file for the same box, keeping its place, size, fit and effects. A theme's background picture changes the same way, and a right-click on Media in the Add toolbar places a picture or video from the media bin.

### Better

- **Timer settings with a click.** A click on a timer's card in the Timers tab opens its settings under it, as ⋯ › Edit… does, and a second click folds them away. The card's Start, Stop, Reset and ⋯ keys still do only their own thing.
- **Typing on the slide.** Double-click a text box in the editor and you type in its words where they are, in their own font, size, colour and line breaks, as the screens will show them, instead of in a plain field over them.
- **A click shows your edits.** A click on the slide on screen, or Enter, now puts its latest edits on the screens, with no new transition when nothing changed; before, it did nothing. A message or prop on screen that you edit stays as it was until you click its card, though Hide or its number still takes it off at once, and Theme Editor changes reach the screens with the next slide or a click on the slide on screen.
- **The running timer in the top bar.** With several timers running, the top bar shows the one on a screen first, then the countdown with the least time left, then the one started first, where before it showed the first in the Timers list. It now has room for a name of usual length, which was cut after a few letters, and pointing at it with Quick Help on lists every running timer.
- **New songs go into the playlist.** A song made with New Song while the left column shows a playlist goes into it, just after the open item, and opens there, so you no longer drag it in.
- **A large drop waits for Add.** When one drop would put more than 30 songs into a playlist, they go into the library only, and the notices ask whether to add them to the playlist too; Add puts them where they were dropped, and Library Only leaves the playlist as it was.
- **Every choice in the Shows menu.** A text box's Shows menu in the editor was too short for its list, so the timers at its end looked missing; it now opens as tall as the window allows, with the timers together under a Timers heading.
- **Recent fonts first.** The Font menu, in every editor, lists the eight fonts you chose last at its top, newest first, above the full list. It keeps them between starts.
- **The verse you pick, in the middle.** A reference typed on the Bible page, or a verse found by its words, now brings that verse to the middle of the slides or the page at once.
- **The Bible page follows Russian and Ukrainian too.** With SoftPresenter set to Russian or Ukrainian, the Bible page reads book names and references in that language when nothing typed says otherwise, as it does for German and Spanish. In Spanish, "Cantar de los Cantares", or its start, finds the Song of Songs.
- **Song documents bring their pictures and videos.** A song imported from a song document now brings the pictures and videos its slides show, behind and under its words, copied into SoftPresenter's library (at most 300 MB a file and 1 GB an import; anything larger is used from where it is). Documents of pictures and videos with no words, such as sermon or children's programme slides, weren't imported; they now come in as slides.
- **What's new in your language.** What's new shows each version's notes in SoftPresenter's language (Spanish, Russian, Ukrainian or German) once that version is translated, as this one and the three before it are, and in English otherwise. No native speaker has read the translations yet.
- **TimelyChurch.** SoftPresenter checks TimelyChurch as often as TimelyChurch asks (every 30 seconds when a service is today or tomorrow), fetches a song again only when it has changed there, waits longer each time TimelyChurch can't be reached, and picks up a paused connection by itself. TimelyChurch is still offered only for trying in this build.

### Fixed

- **Presentations dropped on a playlist.** A PowerPoint, a PDF or a folder of pictures dragged onto a playlist was made into slides in the library alone, and the left column switched to the library, so it looked as if nothing had happened. Now the slides go into the playlist where they were dropped, and songs or slides dropped on a playlist that isn't the open one go into it without changing what the window shows.
- **Theme versions stay as set.** With a song on screen in a theme version, adding songs, a Bible passage, a picture or a video to the playlist above it could switch the next slide back to the usual look; it stays in the version now. A version chosen for the item on screen now reaches the screens with the next slide you show from it, where before only opening another song and coming back did.
- **Screens that stopped for good.** The screens, NDI and DeckLink could all stop for good when a screen was hidden, turned off or moved at the wrong moment, and at quit this showed as a crash; they keep going now.
- **Dissolves that cut.** After SoftPresenter started, the first slide whose theme has a picture behind the words cut onto every screen, NDI and DeckLink included, instead of dissolving like the slides after it. A stage screen sent over NDI or DeckLink that shows a picture of an audience screen flashed the new slide before its dissolve, or cut; both dissolve now.
- **Main words in theme versions.** In a theme version whose Main box was a copy (the original deleted), songs showed only their translation on screen, though the previews showed both; they show both now. In the Theme Editor, a copy kept beside the Main box is called "Main (own box)".
- **Return and Space go on with the show.** If Clear All, a layer key, a message's or prop's Show, a macro's Run or another button that changes the screens had the keyboard, Return or Space pressed it; now only a click does, and those keys go on running the show.
- **A prop's timer leaves with the prop.** A timer shown in a prop stayed on the screens when the prop's time to clear itself ran out; now the prop and its timer go together, and the timer keeps counting.
- **Files dragged from a chat program on a Mac.** A song bundle or other file dragged straight out of a chat program, which macOS wouldn't let SoftPresenter open, was said not to be a song bundle. SoftPresenter now tries again, then asks you to pick that file once in the Open window, which takes only the file you dropped (never a folder or another file), and if it still can't open it, says to save it to Downloads first.
- **Edit opens without scrolling.** Going into the Edit view, the song list and the slides scrolled from the bottom to the top; they now open with the chosen song and slide already in view.
- **Values centred in the editor.** In the editor's right column, some values, such as the font style and what a box shows, sat off-centre in their boxes; they are centred now, as the others are.
- **Pasting pictures in the editor.** A picture copied in the editor pasted nothing into another slide or a template; pictures and videos now paste between song slides, templates, props and stage layouts, in the same place and look.
- **Choosing white for words.** With words in several colours, choosing white (or the first word's colour) as the text colour changed nothing; now it sets every word to it.
- **Playlists saved with the window minimised.** With SoftPresenter's window minimised or not being drawn, a change to a playlist, such as a song moved, was saved only at quit; it is now saved a second after the last change.
- **Pictures and videos on slides of their own.** A slide that shows only a picture or video from Media, such as one dragged into a song or added with Add to Song as Slide, looked faint when the theme puts a shade behind the words. Such slides now use the Blank template, so the theme's shade, logo and background stay off them, as when the same file plays from Media; choosing a template for the slide by name brings them back.

## 0.9.0-dev.32 — 30 November 2026 (development build)

Each screen shows only its theme's boxes, and the translations read better.

### New

- **Spanish Bible references.** The Bible page now reads references typed in Spanish, with the books' names and short forms as the Reina-Valera writes them ("Juan 3:16", "1 Corintios 13", "Sal 23", "Hch 2:1"), an accent typed or not ("Genesis" finds Génesis), and with a Spanish Bible in use names the books and passages in Spanish. A Spanish name typed only in part ("Ecles 3") reads when the first Bible is Spanish, so words you search for, such as "can", aren't taken for a book. `sp bible language es` and the Аа menu read the page in Spanish. A Spanish speaker hasn't checked the names yet; please tell us of any that read wrong.

### Better

- **Messages and announcements by the transition set.** A message, a prop or the copyright line put over a song played the song's own transition again (with Push, the whole screen pushed), and announcements always dissolved; they now go on by the one chosen under the slides. A song or slide with its own transition still uses it for its slides, and hiding and showing the words still dissolve.
- **VoxLive's captions fade in.** Put on screen, VoxLive's captions came in at once, after an empty slide faded in; the screens now keep the slide they showed until the captions' page has drawn (10 seconds at most), so the fade goes to the captions themselves. Switching the screens off, hiding the words or changing the media meanwhile still happens at once.
- **VoxLive tab.** A click anywhere on a VoxLive screen's card puts its captions on the screens, and a second click leaves them there. The card on screen has an Off Screen button, the only control in the tab that takes them off. The line of capitals under the cards is gone.
- **VoxLive's page stays out of sight.** The window VoxLive's captions are drawn in is kept off every display. Should the computer move it onto one, as when displays change, it is now put back at once, so it can't show the captions over the operator's window.
- **Words you search the Bible for stand out.** In the verses the Bible page finds for words you type, the words you typed are now a little lighter than the rest of each verse, so the eye finds the phrase; a verse too long for its line starts a word or two before them instead of cutting them off. The search no longer minds accents, ё and е, or punctuation: "еще" finds "ещё", "cancion" finds "canción", and "beginning God" finds "beginning, God". The find box's Bible verses are found the same way.
- **The Bible page follows SoftPresenter's language.** With SoftPresenter set to German or Spanish, the Bible page reads book names and references in that language when nothing typed says otherwise, whatever the computer's language; it followed only the computer's. German Bibles' other names (Genesis, Exodus, Levitikus, Sprichwörter, Hohelied, Joël) now read too. A German speaker hasn't checked the names yet.
- **The Stage tab with no stage screen.** The Stage tab used to show only a line and a Set Up Screens… button until a stage screen was set up; it now shows the stage layouts as pictures of what a stage screen would show, as many rows of them as fit without scrolling, with Add a Stage Screen… beside its heading, which adds one and opens it in the Screens window so you can choose where it goes.
- **What a template leaves out.** When a theme's template has no box for words that are in use, such as a third Bible translation or a song's translation, the theme editor now says so with nothing picked: Not shown with this template, each kind of words by name, and an Add a Box button beside each that adds a box for it. A template that leaves nothing out says nothing.

### Fixed

- **Bible verses found by words, under Slides.** With the Bible page set to Slides, words typed in its field listed the verses found as lines to read, as the Page view does; they are now shown as slides, each verse as it will look on screen, with its name and a line of its words under it. Click one to open it among its chapter's slides, picked for Enter. The Page view keeps its list.
- **Each screen shows only the boxes its theme has.** Words a screen's theme has no box for, such as a third Bible translation on a lower third made for two, or a song's translation on a theme with only a Main box, were drawn in the Main box, over its words; that screen now leaves them off. It works on the themes you have, with nothing to change, and boxes dragged off the screen to hide such words are no longer needed. A text box you added to a slide yourself, or moved to a place of its own, shows as before. On a theme whose Main box you deleted and replaced with a box of your own, the main words go in your box.
- **Words that said the wrong thing.** Some lines in the other languages said something the English doesn't: in German, the note in The end of a song window said the mark is left out when there's no room (it moves down, and the words or the mark get a little smaller); in Ukrainian, Fly In said "fly out" and Margins said "text boxes"; in Russian, the Delete key's line called the media bin the Trash and a placeholder was called a draft. These, and about two hundred smaller ones (grammar, the same word for the same thing, a name that would have needed an ending), now read as they should.
- **NDI and DeckLink freezing.** NDI screens and DeckLink outputs could freeze on one picture until SoftPresenter was started again, most likely after its window was resized while a video or a fade was on screen; the screens on HDMI went on. They keep going now.
- **Edit Words keeps what you typed.** Words typed in Edit Words were thrown away, without a word, if SoftPresenter quit before Done was clicked, or if something else opened in its place: a song or Bible passage found with the find box, a catalog song, a prop to edit, or Edit Words for another song. Now they wait with their song, not yet put in it (it may be on screen), and come back when you open that song's Edit Words again; at quit they are kept as Done keeps them, unless the song's words were changed another way meanwhile. Cancel and Escape still throw them away.
- **A name typed just before quitting.** A playlist's or a library's new name, typed but not yet finished with Return, was lost when SoftPresenter quit; it is kept now.
- **VoxLive's captions start fresh.** Taken off the screens and put back, VoxLive's captions still showed the earlier lines, because their page kept running for 15 minutes after it left the screens. It now closes as soon as the captions leave every screen (Off Screen, Clear, another slide, or their screen switched off), and opens anew each time they go back on, so they start with none of the earlier lines.
- **VoxLive came on by a key.** Return or Space could put VoxLive's captions on when a card in the VoxLive tab had the keyboard; now only a click on the card, or its number, puts them on.
- **What the room sees and VoxLive.** The Program preview showed VoxLive's captions even with the room's screen set to leave them out (while another screen, a stream, showed them); it now shows them only when the room's screen does.

## 0.9.0-dev.31 — 29 November 2026 (development build)

Pictures and videos in rows, and a way to report a problem from the app.

### New

- **Media in rows.** The media section now lays its pictures and videos in rows, each at its usual size, and shows a row and a half so you can see there is more. Scroll it up and down, or drag its top edge to show a row more, up to three and a half; it remembers the height. In a picture's ⋯ menu, Move Left and Move Right are now Move Earlier and Move Later.
- **Report a Problem or Ask for Something.** One window now tells the SoftPresenter project what isn't working, an idea, or an app or device your church would connect, and it takes Request an Integration's place. Open it with Report or Request… under Settings' list (where Set up SoftPresenter… was), in Settings › About, or from the Integrations card. While "Include this computer's details and its recent log" is ticked, it also sends SoftPresenter's version, the system, the processor, the memory, the graphics, the displays and screens, the app's language, and up to 200 lines of the log about the graphics, the screens and video, cleaned as the anonymous reports are: no song words, no Bible text, no file names. See What's Sent shows all of it; untick it and only what you typed goes, with the version and the system. No name, no email, and nobody writes back: fixes and new things show in What's new. Set up SoftPresenter… is now a row in Settings › About, and in the Help menu on a Mac.
- **Pair with a code.** `sp remote pair` opens a one-time code of six figures, valid two minutes, that a program (a button panel's, say) types in to run the show without the Remote Control password. It is remembered as a device of its own that only runs the show: nothing it sends makes, edits or deletes anything kept, though a macro it runs does the steps you gave it; `sp remote pair --editing` lets it edit too. Five wrong codes close the pairing, and `sp remote` lists a paired program with what it may do.
- **Remote Control on this computer.** `sp remote listen this-computer` keeps Remote Control listening on this computer only, for a remote that runs here; other devices can't connect. `sp remote listen network` goes back to every network.

### Better

- **Animation tab in two rows.** The Edit view's Animation tab is now two rows that never move, Comes on and Goes off, each an effect with a line under it saying what will happen ("On a click of Next, a paragraph at a time, over 0.5 s."). The dots beside an effect open the rest in a small panel over the rows: From or To for a fly, Starts, Lasts, Delay, and By paragraph for text. Click order is below, as before. Nothing saved changes.
- **A picked box shows on light.** A picked box's white outline in the Edit view now has a thin dark edge, so it shows on the Light backdrop and on a light slide.
- **A mark under each language in the end-mark window.** For a song with a translation, with Under set to Each language, the small slide in The end of a song window, and the one in Settings › Slides, now show a mark under each language, each in its own words' size and colour, as the screens do; they showed one mark whatever was chosen. A large mark is drawn smaller where the small slide has no room for it.
- **The setup's Bibles step without a pause.** The John 3:16 picture beside the Bibles is now read away from the window, so the window doesn't wait while it is read when you choose a Bible; the picture shows as soon as that Bible is read.

### Fixed

- **Videos opening on a Mac.** On a Mac, a video the Mac's own player opens (an MP4 or MOV), such as the Announcements layer's video at start, no longer holds up the window, `sp` or the screens while the Mac reads the file: until it has opened, the Announcements layer shows the video's still, and the media layer keeps what was on screen. A Mac kept one waiting for minutes behind a macOS question about the Documents folder that nobody had answered. One the Mac's own player hasn't opened within 10 seconds is now handed to FFmpeg instead, and on a Mac the Announcements layer now says, as the media layer does, when its video hasn't started after 10 seconds, and takes that back once it starts or the layer goes on to something else. A video in a followed folder that the Mac's own player plays also goes round again, rather than stopping on its last picture, while a new file is still opening. Windows and Linux are unchanged.
- **Dissolves go on when a screen's window is uncovered.** When another window moved off one of the screens' windows during a dissolve, the dissolve stopped part-way and jumped to the new slide, on every screen and over NDI; it now goes on to its end.
- **Media that isn't there stays in the bin.** A picture or video the media bin had whose file couldn't be reached when SoftPresenter started (on a drive not plugged in, a cloud file not on the computer, a library carried to another computer) left the bin without a word, and the slides and playlists that showed it lost it for good; it now stays, its tile saying Missing (or Can't be read) with Locate… to find the file, a notice says how many, it never goes on screen meanwhile, and it comes back by itself once its drive is plugged in again.
- **Songs that can't be read stay in the library.** A song file SoftPresenter couldn't read at start (cut short by a power cut, saved by a newer version, a cloud file not on the computer) disappeared from the library without a word, so it looked gone before a service; it now stays, with its title, a notice says so at start, with why, and bringing the same song file in again never makes a second copy or writes over it.
- **Search and A–Z in your language.** Typing е didn't find ё, jesus didn't find Jesús, and A–Z put Ё, Є, І, Ї, Ґ, Ñ and the accented letters after all the others; the find box, the library's filter and `sp search` now find a word written with or without ё or its accents, and A–Z puts every letter where its alphabet does (Ё with Е, Ґ after Г, Є after Е, І and Ї after И, Ñ after N, á with a).
- **A start the graphics stop is reported.** When the graphics stopped SoftPresenter starting, no anonymous report went; now, on a Mac or Linux, where anonymous reports are on, one goes with what went wrong before SoftPresenter closes.
- **Skipping the setup's Bibles step.** On a new install, skipping the Bibles step left the Bible page with the Russian Synodal on top and the King James below, even for a church that shows only English. It now takes the recommended Bibles for your first two languages that are already on the computer (SoftPresenter comes with English and Russian ones; nothing is downloaded), and Ready says they are the recommended ones. A church whose languages have no Bible on the computer yet still starts with the Synodal and the King James, and a Bible page saved before (on a computer set up before there was a setup) is left as it is. When you run the setup again, Skip still changes nothing.
- **Try Again on the setup's last page.** When a free songbook's download had failed, Try Again on Ready could download the songbooks that were only ticked on the Songs step, even if you had skipped it. It now asks again only for the songbooks you chose with Continue on the Songs step, and when there are none, the line has Change instead.
- **What went wrong bringing songs in, on the setup's last page.** When songs found on this computer didn't all come in, only a notice said so, hidden behind a first start's setup. Ready's Songs line now says what the notice says too, in amber, after how many did come in, with Change to go back to Songs.
- **The setup's tips name the right click.** The tips at the foot of Ready chose "Double-click a slide" by the key layout, not by Show a slide with, so where One Click had been chosen with SoftProjector's keys (or A Double-Click with the Standard keys) they named the wrong click. They now name the click Show a slide with will have once the setup is finished.
- **Taps on the phone remote show on the phone at once.** What a tap on the phone remote changed, or a command from `sp`, reached the phone only once SoftPresenter had done what came after it, drawing its window again among that: half a second to three and a half seconds later on a computer that draws without a graphics card. It is sent at once now. A key pressed in SoftPresenter's window, and changes to the song list, the playlists and the theme versions, still come a moment later, as before.
- **TimelyChurch refusing for now.** When TimelyChurch turns SoftPresenter's requests down because the church's subscription isn't active or its plan doesn't include it, Settings › Integrations › TimelyChurch and the notices now show TimelyChurch's own message, the connection is kept, and nothing more is asked until you press Check Now or start SoftPresenter again; songs shown meanwhile are still told to TimelyChurch once it answers. Before, SoftPresenter forgot the connection as if the computer had been disconnected there, so it had to be paired again; now only a computer disconnected in TimelyChurch does. TimelyChurch is still offered only for trying, until its Worship API ships.
- **Settings' list always says how each page stands.** Where a page's name is long, its row could show only its green light and leave out what it stands at (Phone remote in Russian, Ukrainian, Spanish or German, with someone connected; AI assistants in English and Spanish); it now shows a shorter form, down to the number alone, or On.
- **The Updates row keeps its height.** In Settings › About, the Updates row could grow taller the moment a newer version turned up whose name is longer than your copy's (0.9.0 finding 0.10.0-dev.12), moving what is under it; it keeps its height now.
- **Anonymous reports and file names with a space before the ending.** A problem with a video whose file name had a space before its ending, such as "Smith funeral .mp4", could put the words of that name in an anonymous report. Such a line is now left out, as every line that names a file already was.
- **Testing switches left set.** The switches for trying out failures (pictures given up, NDI pictures lost, a slow disk, the app quitting by itself, made-up NDI or DeckLink devices) worked in any copy of SoftPresenter when one was left set on the computer, as Windows keeps them; they now work only in a test copy with a data folder of its own, and the log says, as SoftPresenter starts, which are set and which it left alone.

## 0.9.0-dev.30 — 28 November 2026 (development build)

A new first-start setup, SoftPresenter in German, Quick Help on everything, slides shown with a click or a double-click, NDI installed from inside SoftPresenter, a redesigned Edit view, VoxLive captions kept off the screens you choose, song parts in your language, and SoftPresenter on older Intel Macs.

### New

- **A new first-start setup.** The setup now has a welcome and five steps: your church's languages, your songs, your Bibles, the screens, and Ready, which lists what is set with Change beside each line. It fills the window on a first start, every step fits without scrolling, and Settings › Set up SoftPresenter… opens it again as a sheet with your answers filled in. Going through it again without changing an answer leaves your languages, Bibles, screens and keys as they were; songs you left ticked in Settings › Song files › Find songs still come in if you press Bring In and Continue. The welcome asks "Coming from SoftProjector?": Yes gives the key layout Like SoftProjector, a double-click to show a slide and the * * * at a song's end once the setup is finished, and Ready's Keys line says which keys you will have. When you run the setup again, changing the answer to No switches to the Standard keys and one click, and turns the end mark off.
- **Your church's languages choose what is recommended.** The setup's first step asks which languages your church shows and which goes on top. The free songbooks and the Bible for each of those languages are then marked Recommended and chosen to start with, and the Free Songbooks and Bibles windows list those languages first afterwards.
- **Songs already on this computer, in the setup.** The setup's Songs step looks for song libraries, SoftProjector songbooks and song files, as Settings › Song files does, and lists what it finds, ticked to bring in, beside the free songbooks. Nothing comes in until you press Bring In and Continue.
- **Every Bible in the setup.** The setup's Bibles step shows the recommended Bible for each of your languages and every other one under More Bibles, by language. One that isn't on the computer yet downloads with Continue and takes its place on the Bible page once it is here. If that download fails, the Bible page keeps the Bibles it had, a notice says so, and Ready shows it with Try Again.
- **Permissions and anonymous reports on the setup's last page.** What macOS or Windows will ask is a fold on Ready instead of a step of its own, and anonymous reports are Ready's last line, with their On/Off switch and a fold that shows the next report whole. They still start off in the EU, the EEA and the UK.
- **German.** SoftPresenter can be used in German: choose Deutsch in Settings › Language, or start it on a computer set to German, and every word of its window is in German. A German speaker hasn't read them yet, so tell us what reads wrong.
- **German Bible references.** The Bible page reads a reference as German writes it (Joh 3,16-18, 1. Mose 1,1, Röm 8,28, Joh 3,16f, Joh 3,16ff), names a German Bible's books in German with a comma before the verse (Johannes 3,16), and on a computer set to German starts in German.
- **German song parts.** Parts named Vers, Vorrefrain, Brücke, Vorspiel, Schluss or Nachspiel now get the keys and colours of Verse, Pre-Chorus, Bridge, Intro, Ending and Outro, as Strophe and Refrain already did, and Zwischenspiel the colour of Interlude. Song text brought in starts a part at each of those names.
- **Quick Help.** The ? at the top right of the window now switches Quick Help on and off: while it is on, pointing at anything (a key, a field, a switch, a tab, a slide, a row or a card) says what it does, and while it is off no hover hint shows, except why something is greyed and the whole of a name that is cut short. It is off on a new install, and remembered after that. The list of every key is still the ? key on the keyboard, Every key in Settings › Keys, and the Help menu on a Mac.
- **Show a slide with a click or a double-click.** Settings › Keys has a new switch under Key layout, Show a slide with: One Click or A Double-Click. With One Click, a click on any slide puts it on screen, as before. With A Double-Click, a click on a slide of the song or passage already on screen still puts it on screen, so you go through a song with one click; a click on a slide of anything else only picks it (the grey outline), and Enter or a double-click puts it on screen. After a clear nothing is on screen, so a click on any slide only picks it. This works for songs, playlists and presentations in the Service view, and for the slides and the page of the Bible view. A click on a verse of a playlist's Bible passage picks that verse, and Enter puts that verse on, not the passage's first; a click on a chorus that an arrangement sings again picks it at that place, and Enter goes on from there. The arrangement's pills under a song's name still go on with one click, and the keys, the phone remote and `sp` work as before. Until you choose, it follows the key layout: if your Key layout is Like SoftProjector, slides now go on screen with a double-click after this update; choose One Click to keep one click.
- **Install NDI.** Settings › Integrations has an NDI card, with Install NDI where NDI isn't on the computer. One window downloads NDI from NDI's own server, shows or names NDI's licence for you to accept, and installs it. On a Mac and Linux SoftPresenter keeps NDI in its own folder and asks for no password; on Windows it opens NDI's own installer, and Windows asks for an administrator's permission. Esc puts the window away while it carries on, and Cancel deletes what was downloaded.
- **Install NDI where it is needed.** A screen sent over NDI, an NDI Source box in the Edit view and the setup's Screens step each have an Install NDI… key that opens the same window when NDI isn't installed.
- **NDI updates.** The NDI card says which NDI is installed, and Check for Updates asks NDI's server whether its download has changed. When it has, the card says a newer NDI may be available, and Install Update brings it in right there in the row, with a bar and Cancel. Screens already sent over NDI keep working and use the new NDI from the next start.
- **Remove NDI.** Remove… on the NDI card takes away the NDI that SoftPresenter installed, after asking. On Windows it opens NDI's own uninstaller.
- **VoxLive captions per screen.** Each audience screen can now leave VoxLive's captions out, so a stream that carries the songs and the Bible never sends them: in the Screens window, switch VoxLive captions off under that screen's layers (it shows while VoxLive is connected), or use `sp screen NAME voxlive off`. While captions are up, that screen shows nothing in place of the slide, as if it alone were cleared; its media, props and messages stay, and it shows the next verse or slide as usual. Switching it while captions are up changes the screen at once. Every screen shows the captions until it is switched off, and Show Everything leaves the switch as it is. VoxLive's live display isn't opened while no screen going out shows the captions; one already open stays ready for 15 minutes.
- **Group in the editor.** With nothing picked on a song's slide, the Edit view's right side now says which group the slide is in, with Change… to choose another. The slide and the slides after it in its group become that group, as with Group in the slide's menu, and Undo takes it back.
- **Backdrop in the editor.** In the Edit view, a small key beside Grid chooses what shows behind the slide while you edit: Checkered (as it comes, so shadows, outlines and see-through parts show), As on Screen, Light, or The Media on Screen. It shows only where the slide is see-through or plain black; a theme's own background colour or picture is drawn as on screen. It never goes on the screens, and the choice is remembered on this computer.
- **Reorder media by dragging.** In All Media, drag a picture or video to a new place in the media strip, as you already could in a media playlist. A line shows where it will land, nothing moves until you let go, and what is on screen stays on screen. Each one's ⋯ menu has Move Left and Move Right too, and the order is kept for next time.
- **Request an Integration.** The last card in Settings › Integrations, "Don't see what your church uses?", opens a window to tell the SoftPresenter project which app, service or device your church uses and what it should do in SoftPresenter. Only what you type is sent, with SoftPresenter's version and the system: no name, no email, no logs. Nobody writes back; if it's built, What's new says so. What you type stays until it is sent (or SoftPresenter quits), and Open an Issue on GitHub is there too.

### Better

- **Part names in your language.** A slide's Group menu, and Insert Group in Edit Words, now offer a song's parts in the language SoftPresenter is set to: in Russian Куплет 1, Припев, Мост…, in Ukrainian Куплет 1, Приспів, Міст…, in Spanish Estrofa 1, Coro, Puente…; each gets the jump key and colour of its English name (Куплет 2 jumps with S, as Verse 2 does), and a new song with no words starts with Куплет 1 in Russian. The Label menu's labels follow the language too. Songs you already have keep their part names and labels as written, and the menu ticks the part a slide is in whatever language it is named in.
- **End mark under each language.** On a last slide with a translation, the end of a song's mark now goes under each language's words, each mark in the colour and size of the words it is under, where it went under the lowest words only. Stacked, the main language's mark sits between the two languages: if there is no room, the main language's words move up or get smaller for it, by as much as the mark needs, then the mark gets smaller, and only then is it left out; the translation is never moved for it. Side by side, each column has its mark under it. A theme can go back to one mark: its end-mark window has a new row, Under, with Each language or The last words only. At the bottom of the screen there is still one mark.
- **Editor's right side.** The tabs now follow what is picked: the object's own tab (Text, Shape, Picture, Web Page and so on), then Box and Animation. Every row has its name at the left, colours are a row of swatches, and switching Shadow, Outline or a gradient off greys its row instead of taking it away, so nothing moves under the pointer. Copy style, Paste style and Back to theme are at the foot of the Text tab.
- **Add toolbar in the editor.** The Edit view's Add keys are now one floating bar over the slide, each with a picture and a name. Linked Text is among them. It takes the place of the row of word buttons, and of the Add menu over a stage layout; in a small window each key shows its picture alone and says its name under the pointer.
- **List keys in other languages.** In the Edit view, where Add, Duplicate and Delete don't fit over a list, all five keys there now show pictures. Each says its name under the pointer. Before, their lettering was made smaller to fit, so they read as a different kind of key.
- **Slide settings in the editor.** With nothing picked on a song's slide, the Edit view's right side now shows the slide's Label, Template and Go to Next. Before, these were only on the slide's right-click menu.
- **Video tab.** A video on a slide now has its own Video tab in the Edit view, with its file's name, how it fits, and a line saying when it plays. A picture's tab names its file too.
- **Several objects at once.** With several objects picked in the Edit view, a change on the right side now goes to all of them. That includes which shape they are, and how they come on and go off.
- **Change a shape.** A shape's tab in the Edit view has a menu to make it another shape, keeping its place, size and colours.
- **Rename and Duplicate keys.** The Box tab in the Edit view has Rename and Duplicate beside Delete.
- **What a template's box holds.** In a theme's template, a text box's tab says which of a slide's words it holds, and lets you change that.
- **Text tab on one screen.** The Edit view's Text tab now fits the window without scrolling. What is set once opens from a key on its own row as a small panel over the rows: the gradient from the last swatch of Colour, Outline's and Shadow's looks from the dots beside each, margins and the rest of the spacing from Spacing's dots, and breaks, bullets, scrolling and the band behind the lines from Words' dots. Nothing moves when one opens, and a dot on the key marks a setting inside that was changed. Weight sits beside Font, and Back to theme and Clear word styles are under the dots at the foot.
- **Behind is the box's colour.** On the Text tab, Behind now sets the colour of the box itself, and its last swatch opens that colour's gradient. The band of colour behind each line of words (Background, before) is now Band and Covers in Words' dots; slides that have one keep it.
- **Box tab in seven rows.** The Edit view's Box tab is now the same seven rows for every kind of object: Place, Align, Rotate with the two flips beside it, Opacity, Effects, Order and Object. Outline and Shadow are switches on Effects, each with dots beside it that open its look in a small panel over the rows; Outline switches on at 4 points wide. A shape's outline stays on its Shape tab. Align has six keys that line an object up with the slide's sides or middle, full size in every language, and with three or more objects picked two more that spread them out evenly.
- **One place for a box's colour.** The colour behind a text box is now set on the Text tab's Behind row only, and no longer on the Box tab as well. A picture, video, web page, NDI source, AirPlay or screen box has Behind on its own tab, and a shape keeps Fill on its Shape tab. Slides keep the colours they have.
- **Smaller interface sizes.** Settings › Slides › In your window › Interface size now offers 80% and 90% too, for when everything in SoftPresenter's window looks too big, such as full screen on a 1080p display. The buttons, words and columns are drawn that much smaller, so the window has more room; the slides' small pictures and the previews stay sharp, and Settings and the Screens window draw at the same size. `sp settings set interface_size=80` (or `90`) chooses them too. The screens never change.
- **Double-click a verse.** In the Bible view's keypad and lists, a double-click on a verse now puts that verse on screen, as picking it and pressing Enter does; with one verse a slide, Space then goes on to the next verse. One click still only picks a verse, and Shift-click still makes a passage. Before, a double-click opened the verse's whole chapter with the verse picked, and nothing went on screen until Enter.
- **Arrows after a clear in the Bible view.** With nothing on screen, the arrow keys now only pick a verse (outlined, as a picked verse is) and never put anything on screen: after a verse was cleared, the next or previous one; otherwise the passage's first. Enter shows it. Before, → and ← put the next or previous verse straight on screen, and ↓ and ↑ went back to the passage's first verse. Space, Page Down and Page Up, which clickers send, still go on to the next or previous verse as before.
- **NDI trouble in plain words.** When NDI can't be downloaded, SoftPresenter says whether there is no internet, the network blocked the secure connection, the disk is full or the download wasn't what NDI usually sends, with Try Again.
- **NDI is checked before it is used.** The NDI that SoftPresenter keeps in its own folder is checked each time before it is used. On a Mac, macOS must find NDI's own signature on it. On Linux, where NDI's file isn't signed, it must still be the file SoftPresenter installed, by a fingerprint noted beside it; that catches a file that was replaced or damaged, not someone who can change both. A file that fails is not used: SoftPresenter uses the computer's own NDI if there is one, or says NDI isn't installed, and Install NDI puts it right.
- **NDI on Windows waits for clear screens.** NDI's own installer resets a PC's network settings, so on Windows the keys that install or update NDI are greyed while anything is on screen, and say so. An update that finishes downloading after something came on screen waits for you to press Install; it never opens NDI's installer by itself.
- **Updates row.** In Settings › About, Updates now says where things stand in a sentence with a key beside it: Check Now, an amber Open the Download Page for a newer version, or Try Again. While the key does something else than check, a quiet Check Now sits under it, so you can always check again. The row keeps its size whatever it says, so nothing on the page moves.
- **Blocked networks say so.** On a network that checks secure connections, such as some schools, offices and hotels, Check for Updates now says the network blocked it and to try another network. Before, it said there was no connection.
- **Media by its id.** In `sp`, the media commands (`media show`, `media delete`, `media move` and the rest), and a macro's `media` and `announce media` steps, now take a picture's or video's id as well as its number or name. The remote API says so with `by_id` in its `bin` part, for pages that send the id; a number can name another picture once the bin has been put in another order.

### Fixed

- **Older Macs with Intel's own graphics.** SoftPresenter now starts on a Mac whose graphics are Intel's own. It was tried on one, a Mac mini of 2014 (Intel Iris, macOS 11.6), where it now starts and draws slides; before, it waited about 13 seconds there and closed. Every Mac with Intel's own graphics now has its pictures filled in this new way, and no other such Mac has been tried yet. Fades over a playing video are slow on that Mac mini (about 15 pictures a second).
- **Settings and playlists saved again.** A setting, playlist, library or the media bin that couldn't be saved because another program held its file for a moment (a virus scanner, a sync tool) was lost at quit unless something else changed; now SoftPresenter keeps trying, as it does for songs and themes, says when it is saved, and at quit keeps any change it still couldn't save in the library's Not saved folder.
- **End mark on a full last slide.** The mark for the end of a song was left out whenever the words of the last slide filled their box down to the foot of the screen, as eight lines do in a theme whose words take most of the slide. It now shows there too. It first moves down, below the words' box if need be, as far as the screen allows (never off the screen, and never over the copyright line). If there is still no room, the words of that slide are made a little smaller for it, the way the theme already makes words smaller to fit. In a theme that keeps its words' size, the mark is made smaller instead, down to 40% of the words' size; only where there is no room even for that is it still left out. A mark set to Bottom of the screen also shows now wherever it is clear of the words; it used to be left out with the one under the last line.
- **Labels in your language.** A slide's strip now says its label (Blank Slide, Instrumental, Repeat, Spoken Word) in the app's language, as the Label menu does. Before, the strip said it in English.
- **Last slide stays up after Undo or a reload.** With a song's last slide on screen, an Undo or Redo, or the song read again from its file, that took away a slide before it took the slide off the screens; it stays up now, its words still hidden if they were.
- **VoxLive captions stay on when VoxLive's list changes.** With one VoxLive screen's captions up, deleting another VoxLive screen in VoxLive could take the captions off, or put a different VoxLive screen's captions up instead, once SoftPresenter saw the new list; now they stay on with nothing reloaded, whatever is made, renamed, deleted or moved in VoxLive's list. Only deleting the VoxLive screen whose captions are up takes them off, and the notices name it. The VoxLive tab's cards now also show each screen's language and what it shows under its name; before, they did only for a screen with no language.
- **Double-click with the whole passage on one slide.** With Options › Each slide shows set to The whole passage, a double-click on a verse made its whole chapter into one slide, starting at verse 1. Now it shows only the verse you double-clicked.
- **Double-click on a verse numbered another way.** A double-click on a verse that the first translation numbers in another chapter, such as Romans 16:25 beside the Synodal, opened the wrong chapter with its verse 1 picked, and one with no match there opened without a word. Now a double-click is exactly one click and Enter: it shows that verse, or says there is no such verse, as one click does.
- **Shift-click after the first verse.** In the Bible view's keypad and lists, a Shift-click straight after the first verse clicked since SoftPresenter started took only the verse Shift-clicked. Now it takes the passage between the two, as it does after any other verse.
- **Shift-click after another chapter.** After a passage of another chapter was opened from History, typed in, opened from the playlist or clicked on the page, a Shift-click on a verse took the passage from the verse clicked in the chapter before. Now it takes that verse alone, as after a click on a chapter.
- **Space after a clear and a new lookup.** After a verse was cleared and another passage was looked up in the Bible view, Space or a clicker could put on a verse of the new passage that was never asked for (the one after the cleared verse's place in it). Now Space and a clicker's forward put the verse looked up on screen (the line under the preview names it), its back does nothing, and the arrows pick the verse looked up. The same passage made again or longer (a verse longer, other options, the same passage opened again) keeps the verse cleared, so Space still goes on from it; another verse of the same chapter is shown as any passage looked up is.
- **A song's place after a lookup.** With a song whose chorus comes back (Verse 1, Chorus, Verse 2, Chorus, Verse 3) on its second chorus, on screen or cleared, a Bible passage looked up meanwhile, or Undo or Redo of a change to another song, could make Next put Verse 2 on again. Next now goes on to Verse 3.
- **Media strip scrolls with a mouse.** With more pictures and videos than fit, a mouse's wheel did nothing over the media strip, so the ones past its end couldn't be reached without a trackpad. The wheel now scrolls the strip along.

## 0.9.0-dev.29 — 27 November 2026 (development build)

Keys you can set yourself (with a layout like SoftProjector's), a mark for the end of a song, safer saving, a display that stays awake while the screens are on, videos that open without holding up the window, a calmer Remote Control, and Delete that takes the box you just added.

### New

- **Key layout.** Settings › Keys has a switch, Standard or Like SoftProjector, that gives Esc and the F keys the jobs they have in SoftProjector. In Like SoftProjector, Esc hides the words and leaves the background up, F5 shows what is picked, F2 adds to the playlist and F1 clears everything; on a Mac, where the F keys are the system's, only Esc and "." change.
- **Set what each key does.** Settings › Keys lists what each key that runs the show does, with a chooser beside each to change it. Esc, F1 to F12 (not on a Mac), Space, the arrows, Page Down and Page Up, Home, End and "." each do one thing or nothing; a changed row says what it did at first, and Reset to Defaults puts them all back.
- **Key list follows your keys.** The `?` list and the clear buttons' hints name the keys as Settings › Keys has them now. A clear that no key does is marked "Button only" there.
- **Add a Key.** Any other key, or a clicker's button, can be added in Settings › Keys and given something to do. Click Add a Key… and press it: it joins the top of the list set to Nothing, and its × takes it out again. Enter, Tab, ↑, ↓, /, ? and Delete are kept for what they always do, and it says so.
- **Song end mark.** Settings › Slides can mark the end of a song under the words of its last slide: three stars as it comes, or the mark, size, colour and place each theme chooses. It is off until you switch it on, in the End of a song card or with `sp settings set end_mark=on`. Change how it looks… there opens a small window for the main theme, and a theme's own rows in Edit › Themes have Song end for that theme. The mark is one of seven (stars, dashes, dots, squares), from 40% to 160% of the words' size, in the words' colour or one of eight, under the last line or at the bottom of the screen. The mark is drawn on the audience screens only, in the words' own face, and follows the order the song is sung in: a chorus sung last gets it, a song that loops never does, and blank or disabled slides at a song's end are passed over. Only songs get it, under the song's own words: a deck of slides from a presentation file never does. On a slide with builds it comes once every build has played. It goes with the words when the words are hidden, and is left out where there is no room for it; the words are never moved or made smaller for it. The copyright line's Last slide is now this same slide (the last one sung with words), where it was the last slide written.

### Better

- **Calmer Remote Control.** With a phone's page open and nothing happening, the app now wakes about a fifth as often and uses much less of the computer.

### Fixed

- **Delete a new web page box.** In the Edit view, Delete, Backspace or Undo now takes away a Web Page box straight after you add it, as with any other box; its address can still be typed at once. Before, none of them did anything until you clicked another box and back.
- **Escape out of a field.** In the Edit view, Escape out of a field in the inspector, such as a web page's address or the slide's notes, now only leaves the field, and the box stays picked. Before, it let go of the box too, so a Delete after it took the slide instead.
- **Delete in the Theme Editor.** In the Theme Editor, Delete right after adding a box now takes that box away. Before, with a theme picked in the list, it asked about deleting the theme until you clicked the box.
- **Damaged settings kept.** A settings file damaged by a power cut was saved over, losing its screens, transitions or lists; now it is kept and you are told. SoftPresenter starts with new settings, keeps the old file beside it, and says in the notices where it is. This covers the screens (with their NDI names), the settings (with the transition), the playlists, libraries, media bin, audio playlists, macros, timers, messages, props, stage layouts and the Bible page and its history. A file another program holds open at the start is never saved over until SoftPresenter starts again. Saving also waits until each file, songs and themes included, is whole on the disk before it takes the old one's place, so a power cut leaves the old file or the new one, never an empty one; and it never holds up the window, even while you drag a slider.
- **Changes just before quitting.** A setting or playlist changed from the phone, `sp` or an assistant a moment before quitting, while SoftPresenter's window wasn't being drawn (covered, minimised or only just opened), could be lost; it is saved now.
- **A failed save is tried again.** When a song or theme couldn't be saved because another program held its file for a moment (a virus scanner, a sync tool), the change was lost at quit; now SoftPresenter keeps trying, says when it is saved, and at quit keeps any change it still couldn't save in the library's Not saved folder.
- **Saved when Windows shuts down.** When Windows signed out, restarted or shut down with SoftPresenter open, the last second's changes and any files still being saved were lost; now SoftPresenter saves and closes first, as it does when you quit it, and if that takes a moment, SoftPresenter gives Windows the reason "Saving…" for its shut-down screen (not yet seen on a real shut-down). When an installer asks SoftPresenter to close because it needs a file SoftPresenter uses (a driver update run during the week, say), SoftPresenter saves everything and stays open, so the screens keep going.
- **Window froze opening videos.** Showing a video could freeze SoftPresenter's window for seconds on a busy or slow PC; the window now carries on at once. The screens keep what they showed, the earlier video still playing, until the new video's first picture is ready, for ten seconds at most: a video that hasn't started by then is named in the notices, the screens go on without it, and it still shows if it starts later (the notice goes once it starts, or once something else is shown or the layer is cleared). `sp media show` answers at once.
- **Stuck on the last picture before a new announcements video.** A new video in a followed folder that never started could leave the video before it stopped on its last picture for good; that video now plays round again until the new one starts, and the notices name the new one until it does, or until the layer goes on to something else.
- **Media playlist stuck on a video that won't play.** A media playlist playing on the media layer could stop for good on a video of it that never started or couldn't play; it now goes on to its next item once that video has been up as long as a picture (ten seconds for one that hasn't started), and the notices name the video until it plays on a later turn. If none of its videos will play, it stops going round after one round and says so.
- **Keys after the Theme Editor.** With the Theme Editor open, Go to the Slide on Screen (Command-L), a Bible passage asked for from the command line or the phone, a find result opened, an import finishing or a new song put the editor away but left it half open: Space, the arrows and `/` then did nothing in the Service view until the editor was opened and left again. Those keys now work at once, and the editor is closed and its theme saved. The slide on screen is not drawn again for it: a theme changed there reaches the screens with the next slide, as before, and at once only when the editor is left with Done or by going to another view.
- **Display stays awake.** While a screen is on, SoftPresenter now asks the computer to keep its display on and not to go to sleep when nobody touches it, and on Windows the screen saver doesn't start either (not yet tried on a Mac). Before, on a laptop at its usual settings, a long sermon on one slide could end with the projector black or showing the lock screen. This is so on a Mac, on Windows, and on Linux with GNOME, and a laptop showing the slides in a window (mirrored to a projector, say) counts too; switch the screens off, or quit SoftPresenter, and the computer's own settings apply again. On a computer with one display, where the screens show in a window, it stays awake while SoftPresenter's screens are on; switch the screens off to let it sleep.
- **A command with a word missing.** A command from the phone or `sp` with a word missing, such as `theme` on its own, could close SoftPresenter in the middle of a service; now it says what the command needs.

## 0.9.0-dev.27 — 27 November 2026 (development build)

A What's new window, a search that stays after a drag, AirPlay by name, a tidier Find songs, and quieter VoxLive notices.

### New

- **What's new window.** What's new in Settings › About now opens a window with each version's changes, and needs no internet. On a Mac it is in the Help menu too. Each change is a short name and one plain sentence, in New, Better and Fixed, with the versions before it below to scroll through; before, the key opened the list of changes on GitHub.

### Better

- **Search stays after a drag.** After you drag a song or passage from the find box, its words and results stay, ready for the next one. This is so for a drop into the playlist, onto a placeholder, or onto a playlist or library in the left column. The box gives the keys back at once, so Space, the arrows and a clicker run the slides, and the list dims and says so; click the box or press / to type in it again. Escape, or a click anywhere else, closes the search.
- **Dropped songs wait.** A song or passage dropped from the find box no longer opens or moves the slides; its row flashes orange instead. What you had open stays open, and the slides stay where they were, even when it goes in above them. The row is brought into view if it landed out of sight; click it when you want it.
- **Last item reaches the top.** The last item of a playlist can now be scrolled to the top of the slides, like any other. Clicking it in the playlist takes it there, and a faint line under it marks the end of the playlist.
- **Ticking rows in Find songs.** In Settings › Song files › Find songs on this computer, ticking or unticking a row no longer moves anything on the page. The key always reads Import New Songs, greyed with nothing new ticked, and how many new songs come in is said beside it; before, the key's words and width changed with every tick ("Import 3,518 New Songs"). A database copied while SoftProjector had it open now says so once, under the first of its libraries, instead of under each of them.
- **Reasons under the name.** In Find songs, why a songbook couldn't be read now sits under its name, in two lines at most. The whole reason shows when the pointer is over the row. Before, it was squeezed into a narrow column beside the name, where it could take three lines.
- **Find songs, one line.** Find songs on this computer now starts as one line, with Choose a Folder… and Find beside a sentence saying where it looks. A folder you choose joins that sentence by its name, and with three or more it names the first two and counts the others; nothing on the page moves when you choose one, and only a very long name is cut, in its middle. In a narrow Settings window the keys go under the sentence. Before, it started with a row of where it looks in pills, its keys on a line of their own and a note under them.
- **Called AirPlay.** What was Phone Screens is now called AirPlay in SoftPresenter's window and in `sp`, in every language, though boxes already on slides keep their name.
- **Boxes that fill the slide.** A Web Page, NDI Source or AirPlay box added in the Edit view covers the whole slide, and can be moved and sized as usual.
- **Boxes behind the words.** A new Web Page, NDI Source or AirPlay box goes just under the words, so clicking the words still picks them.
- **Empty boxes are shaded.** In the Edit view, a Web Page, NDI Source or AirPlay box with nothing to show dims what is behind it.
- **Pictures go under the words.** A picture or video added in the Edit view goes just above the slide's background (pictures, videos or a full-slide fill), under the words.
- **A thin white outline.** A picked box in the Edit view is outlined in thin white.

### Fixed

- **Reasons in your language.** When a songbook or song file can't be read, Song files and the import's notice now say why in your language. Details and page numbers are in your language too. Before, they said it in English in the middle of a Spanish, Russian or Ukrainian line ("Не удалось прочитать: the file is cut short or damaged…").
- **Drag files in on Linux.** On Linux, files dragged from the file manager onto SoftPresenter now come in on Wayland desktops too (Ubuntu's default), not only on X11. Before, nothing happened when photos, videos or songs were dragged onto the window there; they had to be added with the + button. They also land where the pointer is, as on a Mac: on the playlist, the library or the media strip you drop them on.
- **Fewer VoxLive notices.** When VoxLive can't be reached, one plain notice now comes after two minutes, or at once while VoxLive captions are on screen. It goes by itself when VoxLive answers again, and a look that can't be saved says why plainly too. Before, every drop in the internet brought a stream of notices in technical words.

## 0.9.0-dev.26 — 26 November 2026 (development build)

A second copy of SoftPresenter no longer opens on the same library, where either could save over the other's changes.

### Fixed

- **One SoftPresenter at a time.** Starting SoftPresenter again while it runs now brings the window already open to the front instead of opening a second copy. Before, starting it again (another click on its icon, say, while an update installs) opened a second copy on the same library, with its own audience window and NDI source, and either could save over the other's changes.

## 0.9.0-dev.25 — 26 November 2026 (development build)

SoftPresenter can now find the songs already on this computer and import SoftProjector Bibles, and many things that went wrong are fixed.

### New

- **Find songs on this computer.** Settings › Song files can find the songs already on this computer. It finds SoftProjector's songbooks and its database, libraries of song documents, and folders of song files, in Documents, Downloads, Desktop, SoftProjector's folder and any folder you add. It lists each with how many songs it has, how many are new and how many are already in your library, and nothing comes in until you tick what you want and press Import. Each comes in as a library of its own name with only its new songs; a song already in your library is never brought in twice. Files kept only in iCloud Drive or OneDrive are never downloaded to look at them: a songbook or a folder of songs there is listed as in the cloud.
- **Import SoftProjector Bibles.** SoftProjector Bible files (.spb) can be imported. Drop one on the window, or choose it with Install from File… in the Bibles window, and it becomes one of your Bibles with its name, abbreviation and description, its language filled in from its words for you to check. Before, SoftPresenter said such a file "isn't a Bible file SoftPresenter can read". One of the older kind, which SoftProjector itself no longer opens, is refused saying so.

### Better

- **Less drawing when nothing changes.** With nothing changing, the operator's window is now drawn half as often, once a second, for the clock. It was drawn twice a second, the second time only to look at the displays again, which is now done without drawing.
- **Editing during a video.** Editing a slide during a video now takes less of the computer. While a video plays behind the words, the Edit view is no longer drawn again for every picture of the video (it has no Program preview to show them in).
- **Opacity as a percentage.** The Opacity slider in the editor now says how solid the object is, beside it (75%), and you can type a percentage there. The shadows' Opacity is written the same way, with a space before the % in Spanish, Russian and Ukrainian.

### Fixed

- **The operator's window size.** After its size changes, the operator's window (and Screens and Settings) no longer needs resizing again to be drawn at its own size. Before, it could stop being drawn at its own size after its size changed while the screens were busy drawing, until it was resized again; the log then filled with graphics errors. It now catches up with its size by itself.
- **Questions with three answers.** On Windows, the questions with three answers now show their own words, not Yes, No and Cancel. Before, they showed Yes, No and Cancel instead of their own words, such as Import a Library Folder's "A Folder…" and "Files…" and a song pack's "Replace", "Keep Both" and "Skip".
- **Songbooks cut short.** A SoftProjector songbook kept as text that was cut short while it was copied or downloaded now comes in with a notice saying so. Such a file ends part way through a song, and it used to come in quietly, its last song's words cut off. It now comes in without that song, and a notice says the file was cut short and the songs after it are missing.
- **While choosing files.** SoftPresenter no longer stands still while a window for choosing files is open. Before, while one was open (Add in the media bin or the Audio tab, Import, Export, Install from File…), SoftPresenter stood still until it was closed: a video dragged from that window onto the media bin came in only once the window was closed, and the phone remote and other commands waited. SoftPresenter now goes on while it is open, and what you drag from it comes in at once. On Windows, clicking Add again while it is open brings it back in front, and when it closes the keys you press go to the operator's window again.
- **Oversized songbooks.** A damaged or deliberately oversized SoftProjector songbook can no longer use up the computer's memory as it is imported. What one file can bring in is now bounded, and one that goes past it is refused, saying so.
- **In front of the words.** In the theme editor's Objects list, a shape, picture or video dragged above the text boxes is now drawn in front of the words. Before, one dragged there went straight back under them. The Objects list is at the bottom left. Dragged there now, or moved with Bring Forward or Bring to Front, it is drawn in front of the words, on every slide that uses the template and on the screens at once. It sits in front of all the text boxes or behind them all, and the line shown while dragging says which. A new one still starts behind the words, and Undo puts it back.
- **A steady NDI stream.** A screen sent over NDI now gives whoever watches it a steady run of pictures, as a camera does. The slide on screen is sent again at the screen's own frame rate (it was sent once a second), and a display that is slow to take its pictures (behind an HDMI splitter, say) no longer holds the stream up with it. Before, a fade could stutter on the stream each time such a display fell behind. That display's window is also given the picture it missed the moment it can take it, where it could keep the end of a fade, or the slide before, until the next click. The log no longer counts the rest on a verse between two fades as an NDI picture that "stood still".
- **Quitting on a Mac.** On a Mac, SoftPresenter now saves and closes its screens first when you quit from the Dock, log out, restart or shut down. Before, quitting from the Dock, logging out, restarting or shutting down ended SoftPresenter on the spot: words changed in the last second were not saved, and a screen being sent over NDI could make it crash as it closed. Now it does as its own Quit does.
- **Song changes while quitting.** A change to a song is no longer lost if another program changes its file while SoftPresenter is quitting. A song you changed whose file another program changed while SoftPresenter was quitting is now kept in the library's "Not saved" folder, as one held back earlier already was; before, that one change could be lost.
- **Phones connecting again.** In Phone Screens, a phone that connected again straight after its connection closed is now let in. Before, it could be turned away without a word.
- **Quitting from a script.** When a script or an AI assistant quits SoftPresenter, SoftPresenter now writes its answer before it closes. Before, `sp menu Quit` (from a script, or an AI assistant) could now and then say it couldn't read SoftPresenter's answer, though SoftPresenter quit: on a busy computer it closed before its answer was written. It now waits for its answers to be written before it closes.

## 0.9.0-dev.24 — 26 November 2026 (development build)

On Windows, videos no longer need FFmpeg in the same folder as SoftPresenter.

### Fixed

- **Videos on Windows.** On Windows, videos now play wherever the program is, as SoftPresenter keeps its own FFmpeg in your user folder. Before, videos played only while FFmpeg (which plays them) was in the same folder as SoftPresenter.exe: run on its own from the Desktop, SoftPresenter said FFmpeg wasn't on this computer. SoftPresenter now keeps its own FFmpeg in your user folder and uses that one, wherever the program is: it copies it there from beside the program the first time, or, where it isn't there either, gets it by itself (23 MB, checked before it is used), saying "Getting FFmpeg for videos…" and then "FFmpeg is ready: videos play again". A video added meanwhile goes in the media bin when it is ready, and one on screen starts playing.

## 0.9.0-dev.23 — 26 November 2026 (development build)

Songs can have the chorus after every verse, as SoftProjector sings them, and dropping a video no longer holds the window still.

### New

- **Chorus after each verse.** A song whose chorus is written once is sung with the chorus after every verse, as SoftProjector sings it. A song made from pasted words, imported from a text file or a SoftProjector songbook, or whose words are changed in Edit Words, comes with the arrangement "Chorus after each verse", already chosen, so clicking its first slide and pressing Next goes Verse 1, Chorus, Verse 2, Chorus… A later chorus ("[Chorus 1.2]") is sung from where it is written on; inserts, intros and endings are shown where they are. The arrangement keeps up as the song's parts change until you change it yourself, and so does the "As sung" of songs brought from SoftProjector before. For other songs you already have, choose Chorus After Each Verse in the song's Arrangement menu.

### Fixed

- **Dropping a video.** Dropping a video on the media bin no longer holds the window still while its picture is read. On Windows it could freeze for seconds. The video's tile comes at once and its picture a moment later. One that can't be read leaves the bin with a notice saying why.
- **SoftProjector's part names.** Words pasted or imported the way SoftProjector writes them now come in with every part named and coloured, as a SoftProjector songbook does. These include Куплет 1, Припев, Приспів 1.2, Вставка, Слайд, Окончание and "&Куплет" for more of a verse. Before, some of them ("Вставка", "Слайд", "Припев 1.2", "&Куплет") were taken for words of the part before.
- **A second chorus.** In a SoftProjector song with a second chorus after a verse, the second now takes the first one's place, as SoftProjector sings it. Before, it played the first chorus and then the second one after that verse; the second now takes the first one's place there and from then on.

## 0.9.0-dev.22 — 25 November 2026 (development build, Windows only)

SoftPresenter looks for FFmpeg in more places on Windows, and Settings › Integrations is laid out like the rest of Settings.

### Better

- **Integrations pages.** The pages of Settings › Integrations are laid out in the same cards and rows as the rest of Settings. They are VoxLive, Canva Sync and TimelyChurch, each with what the service shows first (VoxLive's screens, Canva Sync's sync, TimelyChurch's upcoming services), then the presentation or the connection, then the account. What the hints said only under the pointer is written on the page, and Canva Sync's pages are a strip of numbered pictures with the divider ringed. Nothing they do has changed.

### Fixed

- **FFmpeg on Windows.** On Windows, SoftPresenter now also looks for FFmpeg in your own SoftPresenter folder and on the search path. Before, a video said FFmpeg wasn't on the computer when SoftPresenter.exe was run on its own (from the Desktop, say), away from the FFmpeg that comes beside it. It looks in %LOCALAPPDATA%\SoftPresenter\ffmpeg, and its log says where it looked.
- **The notices button.** The number on the notices button sits in the middle of its circle. On Windows it sat high.

## 0.9.0-dev.21 — 25 November 2026 (development build)

A songbook's songs stay in number order in the song list, and long names end in "…" instead of being cut off.

### Fixed

- **Songbook song order.** A songbook's songs now stay in number order in the song list, even after SoftPresenter is restarted. Before, a songbook's library listed its songs 1, 10, 100, 1000… in the song list once SoftPresenter had been restarted, though it listed them 1, 2, 3… right after it was installed. As listed now always follows the library's own order, in every library, so a songbook's songs stay in number order.
- **Long names.** A long name at the top of the song list or under the preview now ends in "…" instead of being cut off. Before, a long library or playlist name at the top of the song list, and a long song name in the line under the preview, were cut off in the middle of a letter. They now end in "…", and resting the pointer on them shows the whole name.

## 0.9.0-dev.20 — 25 November 2026 (development build, Mac only)

Settings › Screens and Phone remote have a new layout, and a screen switched off now keeps where it goes.

### Better

- **Switching a screen off.** A screen switched off now keeps where it goes, so switching it on brings it back exactly as it was. Its On key in Settings › Screens, Off under Output in the Screens window, the X on a screen that fills a display and closing a screen's window all stop it going out and keep its display, its NDI name or its DeckLink format and keyer. Before, Off forgot them and they had to be chosen again. A screen on NDI or a DeckLink output that is switched off goes on sending black, so the stream or switcher keeps it as a source.
- **Phone remote settings.** Settings › Phone remote is laid out in the same cards and rows as the rest of Settings. It has Remote Control (Turn on Remote Control; while it is on, the address to open with Copy; and Port and certificate, folded away under it), Password (Set or Not set yet, with Change Password…, which opens the two fields with Cancel), Connected now and Devices remembered. What the hints said only under the pointer is now written on the page. Nothing it does has changed. Its row in the Settings list no longer cuts its name short in Russian and Ukrainian while people are connected.
- **A card for each screen.** Settings › Screens now has a card for each screen, with an On key, what it is doing and where it goes. It now looks as the design draws it: a line saying how many screens are going out and how many need attention, Identify and the test patterns, All audience screens, All stage screens and Details (a technical line on every card: where it goes in full, see-through or key, theme, layers, edges; remembered), then a card for each screen, audience screens first, with its colour, its name, an On key, what it is doing and where it goes. A screen whose display isn't plugged in has Use a window for now. A click on a card opens that screen in the Screens window, which is where its output, look, background and key are still set, and Add a screen adds one that goes nowhere until it is told where. The card's On key does what Off under Output does: it sends the screen nowhere, and On asks where it goes.

### Fixed

- **The clock.** The clock in the bar along the top sits in the middle of its box. With a one-figure hour (8:51:12) it was pushed to the right, with a gap before it.

## 0.9.0-dev.19 — 25 November 2026 (development build, Mac only)

- The phone remote's preview no longer flickers "What the audience sees" while media plays or a slide changes. Bible, Edit and Settings on the phone, which aren't there yet, are dimmed but answer a tap and say why they wait; before, they looked broken.
- On an Intel Mac, a video behind the words now plays at its own frame rate: a 2015 iMac showed about 10 pictures a second before, and now shows a 30 fps video whole and a 60 fps one at about 53. Slides there also come up sooner: an ordinary slide is drawn in about 12 ms, where it took 53.
- On a slower computer (an Intel Mac, say), keys pressed quickly one after another now act in turn. Return in the find box and a quick Enter after it left the song open with its first slide picked, not on screen, as if the second press had been lost; now the slide goes on screen, as on a faster computer. In the same way ↓ and a quick Enter in the playlist started the song that was open before instead of the next one, and a letter typed straight after `/` could put a slide of the song on screen (C, the chorus) instead of going into the find box.
- On a big screen, SoftPresenter's window now grows in proportion: full screen on a 27-inch iMac, the library, the preview, the layer keys and the tabs are drawn 25% larger, instead of being thin columns round a huge middle. Automatic goes no larger than 125%. Words stay sharp, and so do the slides' small pictures and the preview. At the usual window size nothing changes. Settings › Slides › In your window › Interface size chooses Automatic (the usual), or always 100%, 125%, 150% or 175%.

## 0.9.0-dev.18 — 25 November 2026 (development build)

- SoftPresenter now runs on Intel Macs as well as on Apple silicon, and on macOS 11 (Big Sur) and later, where it needed macOS 13 before. There is one Mac app for both kinds of Mac.
- A dimmed line under the preview says what Next will put on screen: "Next: Verse 2", "Next: John 3:18", "Next: Amazing Grace, slide 1" when Next would start the song opened or go on into the next one, or "Next: nothing — end of the playlist". It follows the same rules as the key, so it never says other than what Next does; `sp status` says the same. The preview block is a line taller for it.
- With a Bible reading (or a song from a library) still on screen at its last slide, opening a song in the playlist and pressing Next now starts that song at its first slide. Before, Next stayed on the last verse until the reading was cleared. Next always moves what the audience sees; opening a song only lines it up.
- On a Windows PC with no working graphics driver (Device Manager shows "Microsoft Basic Display Adapter"), and in some virtual machines, SoftPresenter closed by itself a moment after starting. It now starts there and shows its slides, working the pictures out on the processor: more slowly than with a graphics card (a full-screen slide can take a few seconds to appear), and a 4K slide packed with small text may be refused as too much to draw. Installing the graphics card's own driver is still the way to make it fast.
- Linux has a package: `softpresenter_<version>_amd64.deb`, for Ubuntu 22.04 and later, Linux Mint 21 and later and Debian 12 and later. `sudo apt install ./softpresenter_….deb` puts SoftPresenter in the applications menu with its icon and `sp` in the terminal, and brings its own FFmpeg, so videos play the same whatever the computer has; `sudo apt remove softpresenter` takes it away again and leaves your songs and settings. Settings › Command line then says sp came with the package.

## 0.9.0-dev.17 — 25 November 2026 (development build)

- A pre-release says so: the setup's first step, and Settings › About under Updates, say "This is a pre-release" with its version, that things may still change while the core of how SoftPresenter works and looks stays, that bugs will be fixed in the versions that come next, and that Check for updates tells you when one is out.
- After a Bible verse shown from the Bible page has been cleared, opening a song in the playlist and pressing Next now starts that song at its first slide. Before, the next verse of the reading went back on screen instead.

## 0.9.0-dev.16 — 25 November 2026 (development build)

- SoftPresenter now sends small anonymous reports of how it runs and what goes wrong (the kind of computer, speeds, crashes), so problems get found and fixed. Never your songs, Bible text, file names or anything about you. They are on unless you turn them off: the setup has a Reports step with the key, and if you already use SoftPresenter a notice says so once, with Turn off beside it; nothing is sent before you have seen one of the two. On a computer whose region is in the European Union, Iceland, Liechtenstein, Norway or the United Kingdom they are off unless you turn them on, and the setup invites you to. Settings › About › Anonymous reports has the On/Off key, See what's sent (the next report, exactly as it would go) and Reset my anonymous id. PRIVACY.md says what is sent, where it goes and that it is kept for 90 days.

## 0.9.0-dev.15 — 25 November 2026 (development build)

- A big import no longer freezes the app while its songs are saved. Installing a free songbook or importing hundreds of songs on a slow computer (on Windows, where each new file is checked for viruses) left the window and `sp` unanswered for minutes until every song was written; now the songs are written in the background while you carry on, and quitting waits, saying so, until the last one is saved.
- A fade to the next slide or verse asks less of the graphics card: each screen now draws only the new picture, once, where it used to draw the old picture again as the fade began and the new one again as it ended. On large screens, such as 4K with a photo behind the words, the screens are held up less at each change.
- The first time you open the Bible view after starting the app, the window no longer stands still for a moment while the Bibles are read: the translations you use are read in the background as the app starts.
- Looking up a passage in the Bible view, or opening a long song, no longer makes the window stand still for a moment on a slower Mac or PC while the slides' small pictures are drawn: they fill in over the next moments instead, and the window answers at once.
- On Windows and Linux, a placeholder's name in the playlist no longer jumps a little when you start renaming it; the words stay where they were, as on a Mac.
- You can check for a newer version yourself: SoftPresenter › Check for Updates… on a Mac, or Settings › About › Check for updates on any computer. It says "You have the newest version (0.9.0)", or which version is available with a key that opens its download page, and when it last checked. It asks only when you click, never in the background. A development build says the same of development versions, with its full number (0.9.0-dev.15), which About now shows too.
- The Bibles window lists Bibles in the languages you use first, under Your languages, then the rest under Other languages: SoftPresenter's language, your computer's preferred languages and the languages of Bibles you installed. With the app in Russian, the Russian Bible to download is at the top instead of near the end of the list; `sp bibles` lists them the same way.
- The phone Remote Control page speaks Russian and Ukrainian too, following the app's language.
- Song parts named in Russian, Ukrainian or Spanish (Куплет 2, Припев, Приспів, Estribillo…) get the same colours and jump keys as English ones: C goes to «Припев», S to «Куплет 2».
- The app can be used in Russian: choose Русский in Settings › Language or in the setup, and every button, menu, notice and window changes at once, in plain church words (Служение, список, куплет, припев, экраны для зала).
- The app can be used in Ukrainian: choose Українська in Settings › Language or in the setup, or leave it on This computer's on a computer set to Ukrainian, and every window, menu and notice changes at once. Songs and Bibles keep their own languages.
- Settings › AI assistants: a tile's keys are as wide as their words and sit side by side where the tile has room, Get Claude Code ↗ is a key that opens its page, and a tile whose apps aren't on the computer says what it is for ("For the desktop app or Codex").
- Settings › Groups says how many slides of your library use each group ("Not used" for none). In a narrow Settings window, the test patterns on Settings › Screens go on a line of their own under Identify instead of being cut off.
- Settings › Keys shows every row's keys at any size of the window, in every language. Before, a long line pushed the keys off the page and was cut in the middle of a word; now what a key does wraps in its own column.
- The phone Remote Control page has the audio player: the track, Play/Pause, the position, Next and Previous, the volume, Play through, Shuffle, Loop and the crossfade. `sp audio mute on|off` mutes and brings back the level, as the Audio tab's Mute does.
- Settings is regrouped in four groups, The room, On screen, Connect and Advanced, and each row says how its page stands ("3 of 4 on", "1 connected", Off), so a problem shows before anything is opened. General is gone: the copyright line is under Slides, the language under Language and Reload songs under Song files; Command line has a page of its own under Advanced, and Remote Control is now Phone remote.
- Settings › Command line, Song files, About and Groups are cards in the same look as the rest of Settings, with a row and a key for each thing they do. Settings › Screens says how many screens are going out, and Identify and the test patterns sit in one strip above the screens' card.
- Settings › AI assistants is simpler: choose how much an assistant may do (Off, Prepare, or Prepare and run the screens), then Add it or Copy setup on its tile. Copy setup copies a message to paste into Claude, ChatGPT, Gemini or Grok that says how to connect and how to use SoftPresenter.
- Settings › Integrations shows every service as the same card, with its logo, what it brings, how it stands and one key; each opens its page the same way, with the way back at the top. TimelyChurch shows as Coming soon until it works.
- Settings › Language chooses the app's language with one click: This computer's, or English, Español, Русский or Українська, each with its flag.
- The language flags have clean rounded corners and crisp stripes.
- Settings › Slides shows what the room sees with every song: the copyright line drawn on a small slide, where it falls as four keys (First slide, Last slide, Every slide, Nowhere) with your CCLI licence beside them, the transition for all slides as keys with a picture of each (More… for every other kind), Carry on to the next item, and how the slides are laid out in your window.
- The Edit view no longer shows the preview and the clear buttons on the right: the settings there (Shape, Text, Build, and a theme's or a stage layout's own) take the whole column, with far more room. While editing, the keys still clear the screens (Escape, and off a Mac F1 to F6); the buttons are in the Service and Bible views as before.
- The clearing keys work in the Edit view too: off a Mac F1 to F6, as in the Service view, and Escape once nothing is picked, being typed or open there (a first Escape still lets go of the picked box, puts back words being typed or closes a menu; the next press clears the screens, and holding Escape down never does). Space, the arrows and the letters still never change the screens from the Edit view.
- Free songbooks shared by churches can be installed from Import Songs › Free Songbooks… or the setup's Free Songs step: Песнь Возрождения 3300 and others in Russian, Ukrainian, Czech, Slovak, German and English. Each is downloaded from the page that shares it only when you choose it, and its songs come into a library of their own, each with its number. Remove takes out again the songs you haven't changed.
- Songs brought across from another program's library folder are named as their files are, hymn numbers and all (“12 - Amazing Grace”). They used to take the name kept inside each file instead: often the first line with a comma, a garbled name, or another song's. `sp library tidy --titles-from FOLDER` renames songs brought across before, FOLDER being the folder they came from.
- Imported songs come in tidier. Garbled titles such as “╨Ñ╨▓╨░╨╗╨░” come out as the words they should be. A title loses a “.docx” ending and a comma left at its end. “Untitled” becomes the song's first line, and a title that is only a number gets the first line after it (“619 - …”). Stanzas separated by a blank line or a “* * *” line inside one slide become separate slides, and a slide of more than eight lines is shared out. Odd spaces and letters typed in two parts are put right too. `sp library tidy` does the same to songs already in the library: first it lists every change, then `--apply` makes them and keeps a copy of each song as it was.
- Apple Lossless (ALAC) music, as Music saves it, now plays, and so do other formats through the app's FFmpeg; a track that can't play says so.
- Audio plays more smoothly: each track is read a few seconds ahead of where it plays, away from the sound card, so a busy computer doesn't make it stutter; a track that follows another starts on the very next sound with no crossfade set, and a crossfade, a pause, a jump in the track and the volume all move smoothly, with no clicks. A track that came at a different rate from the sound card's is brought to it with better quality, and a surround track is folded into stereo with its centre kept.
- Walk-in music can loop: the Audio tab has Loop beside Play through and Shuffle. On, the playlist starts again from the first track after the last (with Shuffle, in a fresh order, never the same track twice in a row), crossfading as between any two tracks; with Play through off, Loop plays the same track again. A playlist set to Play through before keeps going round as it did; one with Play through on and Loop off now stops after its last track. A track that can't be played is passed over, and if none can, the audio stops and says so once. `sp audio loop on|off` and `sp audio seek 1:23` (or `83`, `+15`, `-15`) work from the command line and the phone's remote, and `sp audio` says what plays, where it is and how tracks follow on.
- The six clear buttons on the right are in the order the screens stack the layers, from the back: Media, Slide, Announce, then Props, Messages and Audio. Their keys are the same.
- The songbooks SoftProjector offers for download (Песнь Возрождения, Євангельські Пісні, Christian Hymns and the others) import now, on every system. They are an older kind of songbook file, which was refused before.
- A zip that holds SoftProjector songbooks imports as it is, by dropping it on the window or with File › Import Songs › Song Files…; no need to unpack it first.
- SoftProjector's song database (`spData.sqlite`) and the songbooks it exports (`.sps`) now import on Windows and Linux too. Before, they imported only on a Mac.
- Connecting an AI assistant is one click: Settings › AI assistants has a tile for Claude, ChatGPT, Gemini and Grok (and Cursor and VS Code under Other apps) with Add, which adds SoftPresenter to that company's apps on the computer, and Remove. Only SoftPresenter's entry in their settings changes, a copy of the settings as they were is kept, and a settings file that isn't valid is left alone. Copy setup copies a message to paste into the assistant: how to connect it, and how to use SoftPresenter.
- Sixty-one more free Bibles can be downloaded from the Bibles window, in 29 languages in all: among them the Chinese Union Version, the Korean 개역한글, the Statenvertaling, Károli, Biblia Gdańska, the Kralická, Diodati and Riveduta, the Swedish Bible of 1917, Daničić-Karadžić in Latin and Cyrillic letters, the Arabic Van Dyck, the Persian Old Version, the Russian Open Bible, and many more in English. Every one is public domain or openly licensed.
- The phone and tablet Remote Control page speaks the app's language: Spanish when the app is in Spanish, from the sign-in on, with the same words as the app.
- Unofficial: an iPhone, iPad or Mac can show its screen in a box on a slide, through its own Screen Mirroring. Switch it on in Settings › Phone Screens; it is off until then, a device shows only where you put a Phone or iPad Screen box, and you're asked before it does. It isn't made or supported by Apple, and an Apple update may stop it working. On a Mac only for now, and without sound yet.
- Claude and other AI assistants can work with SoftPresenter: find songs and Bible passages, make a song from lyrics in one or two languages, and prepare a service's playlist. They can change what is on the screens only if you choose Prepare and run the screens in Settings › AI assistants, and they ask you each time first. Nothing works until you choose Prepare.

## 0.9.0-dev.14 — 24 November 2026 (development build)

- The screens no longer wait for the computer's disk to write the log, which once held them still for half a second.
- A video behind the words no longer freezes on NDI and DeckLink for each slide change: those outputs now show the dissolve the TVs show, and the video keeps moving through it.
- Each NDI screen has a frame rate in the Screens window: 29.97 unless you choose 30, 59.94, 60, 25 or 50. Sending exactly 30 to 29.97 equipment, as before, made a small pause every half-minute or so.
- The stage screen's clock no longer makes the other NDI screens redraw once a second.
- Keying a DeckLink screen is one choice in the Screens window now: Keyer Off, Fill and key, or Over the card's input. Keying makes the screen see-through with premultiplied soft edges, the usual for a switcher's keyer, so only the words are keyed; a keyed screen left solid before is put right when the app opens. When the screen's format isn't the one Desktop Video Setup has, the window says so in amber, with a button to use it.

## 0.9.0-dev.13 — 24 November 2026 (development build)

The first numbered build, with the same number on Mac and Windows. This is everything SoftPresenter could do on 24 November 2026.

### Songs and lyrics

- Songs are slides in groups (Verse, Chorus, Bridge), each with its colour and a letter key (A for Verse 1, C for the chorus).
- Two languages on every slide: the main words, with the translation under them.
- New Song (Command-N) takes pasted words: `[Verse 1]` starts a group, a blank line a new slide, a `--` line the translation.
- Arrangements set the order the groups are sung in; a chorus sung twice shows as ×2, and the slides stand in that order.
- Songs come in from text, rich text, ChordPro, lyric and (on a Mac) Word files, and whole libraries from other presentation apps.
- A .pptx presentation comes in as slides you can edit, or as pictures; PDFs and folders of pictures become picture slides.
- After an import, slides that may need a look (a chart that came in as a picture) wear a Check tag until marked as checked.
- Song packs carry songs, or a whole playlist with its pictures and videos, to another computer in one file.

### Bible

- Type a reference in English, Russian or Ukrainian; nothing goes on screen until you click a verse or press Enter.
- Up to four translations on one slide, lined up verse by verse even where they number verses differently.
- Four Bibles come with the app, and sixteen more install from the Bibles window.
- A Bible file the church already has installs when dropped on the window (Zefania, OSIS, USFM, USX and other formats).
- The page shows the whole chapter, a keypad of all 66 books and History of passages shown; Аа sets its reading language.
- + Add puts the passage in the playlist, and the find box (/ or Command-F) finds passages and verses as well as songs.

### Media and video

- Pictures and videos go in the media bin, stay between runs, and show behind the words or on their own.
- Videos play with their sound and can loop; MKV, WebM, AVI and other formats play with nothing to install on a Mac or Windows.
- Under the preview, a playing video has Play or Pause, Start Over, Forward 10 seconds, a bar to drag through, Loop and Sound.
- The Announcements layer loops pictures, videos or a song's slides before the service, and comes off as the first slide goes up.
- A media playlist can follow a folder: a fresh video put there takes over at the end of the loop, with no black between.
- The Audio tab plays walk-in music from playlists, with shuffle, a crossfade and its own volume.
- Seven sample backgrounds come with the app: Add the Sample Backgrounds, in the menu beside MEDIA.

### Screens, NDI and DeckLink

- Any number of audience screens, each with its own look: on a display, in a window, over NDI or out of a DeckLink card.
- Your own display is never filled; with only one, the audience screen opens in a window until a projector is plugged in.
- A screen takes over its display at once; when its projector goes off it hides, and it comes back when the display returns.
- Moving the pointer over a screen that fills a display shows an X that turns it off, so a wrong display never leaves you stuck.
- Identify Screens shows each screen's name on it; test patterns (colour bars, grid, white) are in Settings › Screens.
- NDI sends only while someone watches, with the sound of what plays; a screen can be see-through, or another's key, for a stream.
- A camera or another computer sending NDI on the network can be shown in a box on a slide.
- DeckLink cards play out over SDI or HDMI, with fill and key where the card can key (Desktop Video 16 or later).

### Stage screen

- Stage screens show the words now, the next slide, the clock, a running timer and a stage message typed in the Stage tab.
- Ready-made layouts: Words and Next, Words Only, Words and Notes, Clock and Timer; one click in the Stage tab switches.
- Edit › Stage designs your own layouts with the slide editor: words, shapes, pictures, videos, web pages and the slide's notes.
- A layout can show a live picture of an audience screen, so the band sees exactly what the room sees.
- With several stage screens, each can show a layout of its own.

### Themes and the editor

- The slide editor places text, shapes, pictures, videos and web pages (on a Mac only), with guides, rulers and undo.
- Words can be styled inside one box: a bold reference, an italic line, one word in a colour.
- SoftPresenter Sans, with Latin, Cyrillic and Greek letters, is built in, so slides look the same on every computer.
- A theme has templates for two-language songs, one-language songs and Bible slides; each audience screen can have its own theme.
- Theme versions: a named look for a moment in the service ("Offering") that one switch puts on every screen whose theme has it.
- Nineteen transitions, for all slides, one song or one slide; builds, scrolling text, and text that shows the clock or a timer.
- Props: a logo or a banner that stays over the slides until taken off.

### Playlists and services

- A playlist is the running order: songs, Bible passages, pictures, videos, media playlists, headers and placeholders.
- The whole playlist shows as one scroll of slides; a click on an item opens it without changing the screens.
- Space and the right arrow go forward, letters jump to a group, Escape (or F1 off a Mac) clears everything; ? lists every key.
- The Show view is now the Service view (Command-1); Bible is Command-2 and Edit Command-3. A Mac's menu bar is six short menus.
- Timers, messages, props, macros, audio and the stage each have a tab of cards under Clear All (Option-1 to Option-7).
- Macros do several things in turn; one can run as the app opens, playing the announcement loop with the audience screens off.
- Undo brings back what was deleted; the app asks first only when Undo can't bring something back.
- The notices button in the top bar keeps what needs your attention; nothing pops up over the show.
- Nothing needs saving: every change is written as you make it, on a Mac into Documents › SoftPresenter, easy to back up.

### Remote control and the command line

- Remote Control runs the show from a computer, tablet or phone on the church's network (Settings › Remote Control).
- It is off until switched on, uses HTTPS and a password of ten characters or more, and answers only the church's own network.
- The page shows what is on screen with a live picture, the playlist, the slides and the tabs; Settings can forget a device.
- `sp` runs the app from a terminal or a script (`sp status`, `sp next`), and installs itself as the app first starts.

### Languages

- The app can be used in Spanish: choose it in Settings › General › Language or in the setup, and it changes at once.
- A few messages that come straight from the video, NDI and DeckLink drivers are still in English.
- Russian and Ukrainian can be chosen too, but the window's words aren't translated into them yet.
- Names the app gives (the first playlist, a new box) follow the language; names the church gave never change.
- The Bible takes references in English, Russian and Ukrainian; imported songs read Cyrillic, in older Windows encodings too.

### Windows

- Windows 10 and 11 (64-bit) builds are in testing; nothing is released yet.
- The package is a zip with the program and its own FFmpeg; it isn't signed yet, so Windows asks the first time ("Run anyway").
- Videos play through that FFmpeg, decoded on the graphics chip where it can be, without a console window opening.
- Screens are listed by the monitors' own names and cover the taskbar on their monitor.
- PDFs come in, and so do presentations as pictures when an app that opens them is installed.
- NDI is found through NDI Tools; the firewall asks once, when NDI or Remote Control is first used.
- The `sp` command installs itself; VoxLive's key and Canva Sync's sign-in are kept in Credential Manager.
- Not yet on Windows: DeckLink outputs, web pages on slides, and Word or OpenDocument files.

### Linux

- Linux builds are in testing; nothing is released yet.
- Displays are listed by the monitors' own names, each once.
- Download NDI… in the Screens window installs NDI for SoftPresenter once you accept NDI's licence, with no admin password.
- VoxLive's key and Canva Sync's sign-in are kept in the system keyring (GNOME Keyring or KWallet).
- Videos need FFmpeg installed on the computer (for example `sudo apt install ffmpeg`).
- Not yet on Linux: PDFs, presentations as pictures, Word or OpenDocument files, and web pages on slides.

### Integrations

- VoxLive: connect with an API key in Settings › Integrations; the church's caption screens become slides and a VoxLive tab.
- A VoxLive screen's look can be changed from Settings, with a preview that starts no translation.
- Canva Sync makes the announcements video from the church's Canva presentation, from the pages above a divider page.
- Sync Now, a macro step or a start-up macro fetches it, and the new video takes over at the end of the loop playing.
- Free songbooks in many languages (development builds only, for now) download in the setup or Settings › Integrations.
- The find box searches them; a song joins the library once put in a playlist, and a church's edits are never overwritten.
- Keys and sign-ins are kept in the computer's secure store (Keychain, Credential Manager or keyring), never in a plain file.

### Fixes worth knowing

- Early builds used more and more memory while they were open; they no longer do.
- Changing or removing a font while SoftPresenter was open could crash it in the middle of a song; it no longer does.
- Clicking through slides faster than the fades could leave a slide stuck or slow the screens; both are fixed.
- When a projector was switched off, its screen could land on the operator's display; now it hides until the projector is back.
- Playlists lost their songs if the library folder moved; songs are now found wherever the folder goes.
- Some looping videos froze on their last picture instead of going round; they loop now.
- Escape in the Bibles window, the playlist chooser or Edit Words cleared the screens; now it just closes them.
- Linux crashed every time it quit; it now quits cleanly.
