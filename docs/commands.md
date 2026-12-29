# Commands

<!-- Made from the command catalog by a test in `crates/sp-app/src/commands/render.rs`. Don't edit it by
hand: run the tests with PC_UPDATE_GOLDEN=1 to write it again. -->

Every command SoftPresenter takes, from `sp`, the remote page, paired devices and AI assistants, one
row per shape. `sp help` gives the same commands with more on each; [cli.md](cli.md) says how to use
`sp`, and [remote-api.md](remote-api.md) how a page or a program sends them.

Who may send each:

- **Computer**: `sp` on this computer. It may send every command.
- **Control**: a remote page signed in with the password, or a device paired with editing allowed.
- **Admin**: a remote page signed in with the password only, never a paired device or a Stream Deck
  key.
- **Buttons**: a device paired to run the show.
- **Room**: a phone joined to the room by its code.
- **Read**: a program paired to read.
- **Assistants**: an AI assistant through `sp mcp`, only in the shapes its tools send, once Settings ›
  AI assistants lets it in, and after a yes where its tool asks for one. With Full control chosen
  there, it may send many more than this column shows: [mcp.md](mcp.md) says which it never may.

"Some shapes" means the role may send some of the command's shapes and not others: a playlist by
its number but not its name, say, or, for a phone away from a Room box, a transition with no direction.
"At a Room box" means the role may send it to a SoftPresenter Room box, and nowhere else.

## Show

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `status` | `status` | What is on screen, what is next, and what is playing. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `status` | `status --wait 5` | The same, once something changes, or when the seconds are up. | Computer | Nothing |
| `until` | `until job 3` | Answered once a job is done, a track, video, screen or connection is as named, or refused with timeout. | Computer | Nothing |
| `ready` | `ready` | Whether all is well for the service: the screens, the sound, a playlist's files and words, and saving. | Computer, Control, Read, Assistants | Nothing |
| `next` | `next` | The next slide on screen. | Computer, Control, Buttons, Room, Assistants | What is on screen or playing |
| `previous` | `previous` | The slide before on screen. | Computer, Control, Buttons, Room, Assistants | What is on screen or playing |
| `first` | `first` | The open item's first slide on screen. | Computer, Control, Buttons, Room | What is on screen or playing |
| `last` | `last` | The open item's last slide on screen. | Computer, Control, Buttons, Room | What is on screen or playing |
| `next` | `next --aim 2` | Next, as if that item of the playlist in front were the open one. | Computer, Control, Buttons, Room | What is on screen or playing |
| `previous` | `previous --aim 2` | Previous, as if that item of the playlist in front were the open one. | Computer, Control, Buttons, Room | What is on screen or playing |
| `go` | `go --aim 2` | A slide of that item of the playlist in front on screen, leaving the window's open item alone. | Computer, Control, Buttons, Room | What is on screen or playing |
| `words hide` | `words hide` | The words off the slide on screen; its background and media stay. | Computer, Control, Buttons, Room (at a Room box), Assistants | What is on screen or playing |
| `words show` | `words show` | The hidden words back on, or else the slide the last clear took off. | Computer, Control, Buttons, Room (at a Room box), Assistants | What is on screen or playing |
| `show-all` | `show-all` | The slide on screen as it is after its last click. | Computer, Control, Buttons, Room, Assistants | What is on screen or playing |
| `pick` | `pick` | The slide picked to go on screen next. | Computer, Control, Buttons, Room (at a Room box), Assistants | Nothing |
| `pick` | `pick 3` | Pick a slide of the song the window shows (a verse in the Bible view) to go on screen next. | Computer, Control, Buttons, Room (at a Room box), Assistants | What is on screen or playing |
| `pick` | `pick next` | Move the pick to the next slide in the order sung, or the one before. | Computer, Control, Buttons, Room (at a Room box), Assistants | What is on screen or playing |
| `show-picked` | `show-picked` | What Enter puts on screen: the slide picked, else the open item from its first slide. | Computer, Control, Buttons, Assistants | What is on screen or playing |
| `group` | `group C` | A group's first slide on screen. | Computer, Control, Buttons, Room | What is on screen or playing |
| `hotkey` | `hotkey A` | The slide with that hot key on screen. | Computer, Control, Buttons, Room | What is on screen or playing |
| `playlist go` | `playlist go 2` | Open a playlist's item as a click does, and a slide of it on screen. | Computer, Control, Buttons, Room, Assistants | What is on screen or playing |
| `continuous` | `continuous on` | After a song's last slide, go on to the playlist's next item, or not. | Computer, Control, Buttons, Room | What is on screen or playing |
| `go` | `go "Amazing Grace"` | Put a song's slide on screen. | Computer, Control, Buttons, Room, Assistants | What is on screen or playing |
| `select` | `select "Amazing Grace"` | Show a song's slides in the window without putting anything on screen. | Computer, Control, Buttons, Room | What is on screen or playing |
| `clear` | `clear` | Take everything off the screens, or one layer. | Computer, Control, Buttons, Room, Assistants | What is on screen or playing |
| `audience` | `audience on` | Switch the audience screens on or off. | Computer, Control, Buttons, Room | What is on screen or playing |
| `stage` | `stage on` | Switch the stage screens on or off. | Computer, Control, Buttons, Room | What is on screen or playing |
| `view` | `view service` | Which view the operator's window shows. | Computer, Control, Buttons, Room | What is on screen or playing |
| `announce` | `announce Notices` | Play a song on the Announcements layer, round and round, from its first slide or the one given. | Computer, Control, Buttons, Room | What is on screen or playing |
| `announce media` | `announce media 2` | Play a picture or video on the Announcements layer. | Computer, Control, Buttons, Room | What is on screen or playing |
| `announce stop` | `announce stop` | Stop what plays on the Announcements layer. | Computer, Control, Buttons, Room | What is on screen or playing |
| `announce media-playlist` | `announce media-playlist Loop` | Play a media playlist on the Announcements layer, from its first item or the one given. | Computer, Control, Buttons, Room | What is on screen or playing |
| `voxlive screens` | `voxlive screens` | The church's VoxLive screens. | Computer, Control, Buttons, Room | Nothing |
| `voxlive show` | `voxlive show 1` | A VoxLive screen's captions on screen, in place of a verse. | Computer, Control, Buttons, Room | What is on screen or playing |
| `undo` | `undo` | Undo the last change to a song, whatever the window shows. | Computer, Control, Room | Something kept; undo takes it back |
| `redo` | `redo` | Do it again. | Computer, Control, Room | Something kept; undo takes it back |

## Songs

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `songs` | `songs` | Every song in the library. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `song new` | `song new "Morning Song"` | A new presentation. | Computer, Control, Room | Adds something new |
| `song new` | `song new "Morning Song" morning.txt` | A new presentation, its words from a song text file. | Computer | Adds something new |
| `song new` | `song new "Morning Song" --words "Wake up, wake up"` | A new presentation, its words given as song text. | Computer, Control, Room, Assistants | Adds something new |
| `song new` | `song new "Morning Song" --blank` | A new presentation of one blank slide. | Computer, Control, Room (at a Room box) | Adds something new |
| `song new` | `song new "Morning Song" --words "Wake up" --theme Hymns --playlist Sunday at 2` | A new presentation with its theme, a blank slide's template, and a playlist it goes into, at a place. | Computer, Control, Room (at a Room box) | Adds something new |
| `libraries` | `libraries` | The libraries, with how many songs each has. | Computer, Control, Buttons, Room, Read | Nothing |
| `library` | `library 2` | A library's songs. | Computer, Control, Buttons (some shapes), Room | Nothing |
| `library open` | `library open Hymns` | Show a library's songs in the window, or all songs. | Computer, Control, Buttons, Room | What is on screen or playing |
| `song delete` | `song delete "Morning Song" --yes` | Delete a song. | Computer, Control | Deletes, or takes out of a list; nothing takes it back |
| `library new` | `library new Hymns` | A new library. | Computer, Control, Room | Adds something new |
| `library rename` | `library rename Hymns to Classics` | Rename a library. | Computer, Control, Room | Something kept |
| `library delete` | `library delete Hymns` | Delete a library; its songs stay. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `library list` | `library list` | The libraries, as the window lists them. | Computer, Control, Buttons, Room, Read | Nothing |
| `library move` | `library move Hymns up` | Move a library up or down the list of libraries. | Computer, Control, Room | Something kept |
| `library add` | `library add "Amazing Grace" to Hymns` | Add songs to a library. | Computer, Control, Room | Adds something new |
| `library remove` | `library remove "Amazing Grace" from Hymns` | Take songs out of a library. | Computer, Control, Room | Deletes, or takes out of a list |
| `library tidy` | `library tidy` | List the changes that would put songs' titles and words right. | Computer | Nothing |
| `library tidy` | `library tidy --apply` | Put songs' titles and words right, keeping a copy of each file. | Computer | Something kept |
| `song rename` | `song rename "Morning Song" to "Evening Song"` | Rename a song. | Computer, Control, Room | Something kept; undo takes it back |
| `song duplicate` | `song duplicate "Amazing Grace"` | Make a copy of a song, and put it in a playlist too: just after the song there, or at a place. | Computer, Control, Room | Adds something new |
| `song theme` | `song theme "Amazing Grace" Classic` | The theme a song shows in, or the main one. | Computer, Control, Room | Something kept; undo takes it back |
| `song transition` | `song transition "Amazing Grace" fade 1` | How a song's slides change, or none. | Computer, Control, Room (some shapes) | Something kept; undo takes it back |
| `song info` | `song info "Amazing Grace"` | A song's details: artist, author, publisher, year, CCLI number. | Computer, Control, Buttons, Room, Assistants | Nothing |
| `song info` | `song info "Amazing Grace" author=Newton year=1779` | Set a song's details. | Computer, Control, Room | Something kept; undo takes it back |
| `song words` | `song words "Amazing Grace" "[Verse 1]\nAmazing grace, how sweet the sound"` | Replace a song's words with song text given in the request (32 KB at most). | Computer, Control | Something kept; undo takes it back |
| `song loop` | `song loop Announcements on` | Loop to First Slide: Next on the song's last slide goes back to the first. | Computer, Control, Room (at a Room box) | Something kept; undo takes it back |
| `song steps` | `song steps Announcements at-once` | Whether a song's slides bring their parts one click at a time, as made, or have everything on them at once. | Computer, Control, Room (at a Room box) | Something kept; undo takes it back |
| `search` | `search grace` | Songs with those words in their title or slides. With a limit: the best that many, as the find box finds them. | Computer, Control, Buttons, Room, Assistants | Nothing |
| `song arrangements` | `song arrangements "Amazing Grace"` | A song's arrangements. | Computer, Control, Buttons, Room | Nothing |
| `song arrangement` | `song arrangement "Amazing Grace" use Short` | The arrangement a song is sung in, or none. | Computer, Control, Room | Something kept; undo takes it back |
| `song arrangement` | `song arrangement "Amazing Grace" set Short V1 C V2 C` | Make or change an arrangement: its groups, in order. | Computer, Control, Room | Something kept; undo takes it back |
| `song arrangement` | `song arrangement "Amazing Grace" delete Short` | Delete an arrangement. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `song arrangement` | `song arrangement "Amazing Grace" chorus-after` | Sing the chorus after each verse. | Computer, Control, Room | Something kept; undo takes it back |
| `catalog` | `catalog` | The catalog's languages downloaded: songs, sizes, when fetched and checked. | Computer, Control, Buttons, Room | Nothing |
| `catalog search` | `catalog search grace` | Songs of the catalog with those words in their title or first lines. | Computer, Control, Buttons, Room | Nothing |
| `catalog list` | `catalog list en` | A language's songs in title order. | Computer, Control, Buttons, Room | Nothing |
| `catalog add` | `catalog add abc123` | Put a catalog song in the library. | Computer, Control, Room | Adds something new |
| `catalog newer` | `catalog newer` | Songs of the library with a newer version waiting, or dropped. | Computer, Control, Buttons, Room | Nothing |
| `catalog use-newer` | `catalog use-newer "Amazing Grace"` | Take a song's newer version from the catalog. | Computer, Control, Room | Something kept; undo takes it back |
| `catalog keep-mine` | `catalog keep-mine "Amazing Grace"` | Keep your version of a song, and not be offered the newer one again. | Computer, Control, Room | Something kept |
| `song text` | `song text "Amazing Grace"` | A song as song text. | Computer, Control, Buttons, Room, Assistants | Nothing |
| `song text` | `song text "Amazing Grace" grace.txt` | Replace a song's words from a song text file; its slides keep their looks. | Computer | Something kept; undo takes it back |

## Slides

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `slides` | `slides "Amazing Grace"` | A song's slides. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `slides item` | `slides item 2` | The slides of a playlist's item: a song, or a saved Bible passage. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `slides` | `slides "Amazing Grace" --full` | Every slide of a song with its objects and looks, in one go. | Computer, Control, Buttons, Room, Read | Nothing |
| `slide` | `slide "Amazing Grace" 2` | A slide's objects: words, place and look. | Computer, Control, Buttons (some shapes), Room, Read | Nothing |
| `slide item` | `slide item 2 1` | The same for a slide of a playlist's item. | Computer, Control, Buttons, Room, Read | Nothing |
| `slide text` | `slide text "Amazing Grace" 2 "New words"` | An object's words. | Computer, Control, Room | Something kept; undo takes it back |
| `slide style` | `slide style "Amazing Grace" 2 size=90` | An object's look, on one slide or all of them. | Computer, Control, Room | Something kept; undo takes it back |
| `slide style keys` | `slide style keys` | The settings slide style takes. | Computer, Control, Room | Nothing |
| `slide frame` | `slide frame "Amazing Grace" 2 1 x=100 y=100 w=800 h=400` | Where an object sits, in the slide's pixels. | Computer, Control, Room | Something kept; undo takes it back |
| `slide add` | `slide add "Amazing Grace" "New words"` | A new slide, at the end unless after another. | Computer, Control, Room | Something kept; undo takes it back |
| `slide add` | `slide add "Amazing Grace" after 2 --blank` | A new empty slide, laid out like the one before it. | Computer, Control, Room (at a Room box) | Something kept; undo takes it back |
| `slide add` | `slide add Announcements --media "Welcome.png"` | A new slide that shows a picture or video from the media bin. | Computer, Control, Room (at a Room box) | Something kept; undo takes it back |
| `slide delete` | `slide delete "Amazing Grace" 2` | Delete slides: one, or several (1,3,5, 2-4, #IDs) found first, as one undo step. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `slide duplicate` | `slide duplicate "Amazing Grace" 2` | Make a copy of slides: one, or several, the copies after the last of them. | Computer, Control, Room | Something kept; undo takes it back |
| `slide move` | `slide move "Amazing Grace" 2 to 1` | Move slides to another place: one, or several together in their order. | Computer, Control, Room | Something kept; undo takes it back |
| `slide group` | `slide group "Amazing Grace" 2 Chorus` | A slide starts a group of that name, or renames its group. | Computer, Control, Room | Something kept; undo takes it back |
| `slide label` | `slide label "Amazing Grace" 2 Ending` | A slide's label, or none. | Computer, Control, Room | Something kept; undo takes it back |
| `slide notes` | `slide notes "Amazing Grace" 2 "Slow down"` | A slide's notes, or none. | Computer, Control, Room | Something kept; undo takes it back |
| `slide enable` | `slide enable "Amazing Grace" 2` | Switch a slide on again. | Computer, Control, Room | Something kept; undo takes it back |
| `slide disable` | `slide disable "Amazing Grace" 2` | Switch a slide off: it is passed over. | Computer, Control, Room | Something kept; undo takes it back |
| `slide checked` | `slide checked "Amazing Grace" 2` | Take the tag off a slide that came in from a presentation needing a look. | Computer, Control, Room | Something kept; undo takes it back |
| `slide hotkey` | `slide hotkey "Amazing Grace" 2 A` | A slide's hot key, or none. | Computer, Control, Room | Something kept; undo takes it back |
| `slide transition` | `slide transition "Amazing Grace" 2 fade 1` | How a slide comes on, or none. | Computer, Control, Room | Something kept; undo takes it back |
| `slide go-next` | `slide go-next "Amazing Grace" 2 8` | On to the next slide by itself after so long, or not. | Computer, Control, Room | Something kept; undo takes it back |
| `slide template` | `slide template "Amazing Grace" 2 Lyrics` | The template a slide uses, or the automatic one. | Computer, Control, Room | Something kept; undo takes it back |
| `slide media` | `slide media "Amazing Grace" 2 Sunrise` | A picture or video behind a slide, or none. | Computer, Control, Room | Something kept; undo takes it back |
| `slide macro` | `slide macro "Amazing Grace" 2 Start` | A macro a slide runs when it goes on screen, or none. | Computer, Control, Room | Something kept; undo takes it back |
| `slide timer` | `slide timer "Amazing Grace" 2 Countdown` | A timer a slide starts when it goes on screen, or none. | Computer, Control, Room | Something kept; undo takes it back |
| `slide web` | `slide web "Amazing Grace" 2 example.org` | A live web page on a slide. | Computer | Something kept; undo takes it back |
| `slide web` | `slide web "Amazing Grace" 2 off` | Take a slide's web page off. | Computer, Control, Room | Something kept; undo takes it back |
| `object list` | `object list slide "Amazing Grace" 2` | The objects of a slide, a prop, a template or a stage layout, with their ids. | Computer, Control, Buttons, Room, Read | Nothing |
| `object info` | `object info prop Welcome Title` | One object and every setting it keeps. | Computer, Control, Buttons, Room, Read | Nothing |
| `object keys` | `object keys` | The settings object set and object add take. | Computer, Control, Buttons, Room, Read | Nothing |
| `object add` | `object add slide "Amazing Grace" 2 text "Welcome" size=80` | An object, as the editor's Add menu makes it: text, a shape, NDI, AirPlay or linked text. | Computer, Control, Room | Something kept; undo takes it back |
| `object add` | `object add prop Welcome media "Welcome.png"` | A picture of the media bin, copied into the app's pictures. | Computer, Control, Room | Something kept; undo takes it back |
| `object add` | `object add prop Welcome web example.org` | A live web page box. | Computer | Something kept; undo takes it back |
| `object set` | `object set prop Welcome Bar fill=#c00000 corners=20 x=100` | An object's settings, as the inspector's tabs have them. | Computer, Control, Room | Something kept; undo takes it back |
| `object set` | `object set prop Welcome "Web page" url=example.org` | A web page box's address. | Computer | Something kept; undo takes it back |
| `object delete` | `object delete prop Welcome Bar` | Delete an object. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `object duplicate` | `object duplicate template Evening Lyrics Logo` | Make a copy of an object beside it. | Computer, Control, Room | Something kept; undo takes it back |
| `object order` | `object order prop Welcome Bar front` | Move an object up or down the stack, or to a place in it. | Computer, Control, Room | Something kept; undo takes it back |
| `object rename` | `object rename stage Band 3 "Big clock"` | Rename an object. | Computer, Control, Room | Something kept; undo takes it back |
| `object hide` | `object hide prop Welcome Bar` | Hide an object, or show it again. | Computer, Control, Room | Something kept; undo takes it back |
| `object lock` | `object lock template Evening Lyrics Logo` | Lock an object so a click on the slide leaves it, or unlock it. | Computer, Control, Room | Something kept; undo takes it back |
| `object builds` | `object builds slide "Amazing Grace" 2` | How each object of a slide or a prop comes on and goes off, and the order clicks set them going. | Computer, Control, Buttons, Room, Read | Nothing |
| `object build` | `object build prop Welcome Sun in fly side=left seconds=1 start=click` | How an object of a slide or a prop comes on or goes off, as the Animation tab sets it. | Computer, Control, Room | Something kept; undo takes it back |
| `view words` | `view words` | Edit Words: a song's words as text to change. | Computer, Control, Room | What is on screen or playing |

## Playlists

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `playlists` | `playlists` | The playlists; with --rev, each one's revision and the order's. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `playlist` | `playlist` | A playlist's items: the one in front, or the one named. | Computer, Control, Buttons (some shapes), Room, Read, Assistants | Nothing |
| `playlist open` | `playlist open Sunday` | Show a playlist in the window. | Computer, Control, Buttons, Room | What is on screen or playing |
| `playlist add` | `playlist add "Amazing Grace"` | Add a song to a playlist: at its end, or at a place. | Computer, Control, Room, Assistants | Adds something new |
| `playlist new` | `playlist new Sunday` | A new playlist. | Computer, Control, Room, Assistants | Adds something new |
| `playlist rename` | `playlist rename Sunday to Easter` | Rename a playlist. | Computer, Control, Room | Something kept |
| `playlist delete` | `playlist delete Sunday` | Delete a playlist. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `playlist remove` | `playlist remove 2` | Take items out of a playlist: one, or several (1,3,5, 2-4, #IDs) found first, as one undo step. | Computer, Control, Room, Assistants | Deletes, or takes out of a list; undo takes it back |
| `playlist move` | `playlist move 2 to 1` | Move items of a playlist to another place: one, or several together in their order. | Computer, Control, Room | Something kept |
| `playlist move` | `playlist move Sunday up` | Move a playlist up or down the list of playlists. | Computer, Control, Room | Something kept |
| `playlist header` | `playlist header Worship` | A header in a playlist. | Computer, Control, Room, Assistants | Adds something new |
| `playlist media` | `playlist media 2` | A picture or video from the media bin in a playlist. | Computer, Control, Room, Assistants | Adds something new |
| `playlist media-playlist` | `playlist media-playlist Loop in Sunday` | A media playlist in a playlist, to play round. | Computer, Control, Room | Adds something new |
| `playlist placeholder` | `playlist placeholder Sermon in Sunday` | A place kept in a playlist for something to come. | Computer, Control, Room, Assistants | Adds something new |
| `playlist passage` | `playlist passage "John 3:16" in Sunday` | A Bible passage in a playlist, leaving the Bible page as it is. | Computer, Control, Room, Assistants | Adds something new |
| `playlist fill` | `playlist fill Sermon with "Amazing Grace"` | Fill a playlist's placeholder with a song or a media item. | Computer, Control, Room | Something kept |
| `playlist list` | `playlist list` | The playlists, as the window lists them. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `playlist item` | `playlist item 2 show-with Offering` | A playlist's song or passage goes on screen in that version. | Computer, Control, Room | Something kept |

## Media

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `media` | `media` | The pictures and videos of the media bin; with --ids, each one's id and kind. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `audio` | `audio` | What the audio player is playing. | Computer, Control, Buttons, Room, Read | Nothing |
| `video status` | `video status` | The video playing: where it is, how long it is, its sound. | Computer, Control, Room (some shapes), Assistants | Nothing |
| `video play` | `video play` | Play the video. | Computer, Control, Buttons, Room (some shapes), Assistants | What is on screen or playing |
| `video pause` | `video pause` | Pause the video. | Computer, Control, Buttons, Room (some shapes), Assistants | What is on screen or playing |
| `video restart` | `video restart` | Play the video from its start. | Computer, Control, Buttons, Room (some shapes), Assistants | What is on screen or playing |
| `video seek` | `video seek 30` | Go to a time in the video. | Computer, Control, Buttons, Room (some shapes), Assistants | What is on screen or playing |
| `video loop` | `video loop on` | Loop the video, or not. | Computer, Control, Room | Something kept |
| `video mute` | `video mute on` | Mute the video's sound, or not. | Computer, Control, Buttons, Room (some shapes), Assistants | What is on screen or playing |
| `video end` | `video end next` | What the video does at its end. | Computer, Control, Room (some shapes) | Something kept |
| `video starts-at` | `video starts-at 5` | Where the video starts: here, a time, or its own start. | Computer, Control, Room | Something kept |
| `video ends-at` | `video ends-at here` | Where the video ends: here, a time, or its own end. | Computer, Control, Room | Something kept |
| `video level` | `video level` | Every video's level, from 0 to 100. | Computer, Control, Buttons, Room (at a Room box), Assistants | Nothing |
| `video level` | `video level 80` | Every video's level, on either layer, from 0 to 100. | Computer, Control, Buttons, Room (at a Room box), Assistants | What is on screen or playing |
| `media next` | `media next` | The next picture or video behind the words. | Computer, Control, Buttons, Room | What is on screen or playing |
| `media previous` | `media previous` | The picture or video before behind the words. | Computer, Control, Buttons, Room | What is on screen or playing |
| `media set` | `media set 2 scaling=fill loop=on` | How a picture or video fills the screen, and whether it loops. | Computer, Control, Room | Something kept |
| `media show` | `media show 2` | A picture or video of the media bin behind the words. | Computer, Control, Buttons, Room | What is on screen or playing |
| `media add` | `media add sunrise.jpg` | Add pictures and videos to the media bin. | Computer | Adds something new |
| `media samples` | `media samples` | Add the sample backgrounds to the media bin. | Computer | Adds something new |
| `media delete` | `media delete 2 --yes` | Delete pictures or videos from the media bin: one, or several (1,3,5, 2-4, #IDs) found first. | Computer, Control, Room (at a Room box) | Deletes, or takes out of a list; nothing takes it back |
| `media copy` | `media copy 2` | Copy a picture's or video's file into the library, so that it shows without its drive. | Computer, Control | Something kept |
| `media move` | `media move 2 earlier` | Move a picture or video earlier or later in the media bin. | Computer, Control, Room | Something kept |
| `media move` | `media move 2 to 1` | Move a picture or video to a place in the media bin. | Computer, Control, Room | Something kept |
| `inputs` | `inputs` | The video inputs to add: NDI sources on the network, this computer's cameras and capture cards, and AirPlay. | Computer, Control, Buttons, Room | Nothing |
| `media input add` | `media input add "Camera 1"` | A tile for a video input, at the end of the media bin, named after it. | Computer, Control, Room | Adds something new |
| `media input set` | `media input set "Camera 1" to "STREAM-PC (Camera 2)"` | Another input for an input tile; on the screens too, if it is up. | Computer, Control, Room | Something kept |
| `media input rename` | `media input rename "Camera 1" to Pulpit` | An input tile's name; left out, its input's own name again. | Computer, Control, Room | Something kept |
| `media input mute` | `media input mute Pulpit on` | Whether an input tile's sound is heard when it is up. | Computer, Control, Room | Something kept |
| `backdrop` | `backdrop` | The picture the screens show where they would be black. | Computer | Nothing |
| `backdrop set` | `backdrop set sunrise.jpg --fill` | The backdrop: a picture file or a media bin item. | Computer | A setting |
| `backdrop clear` | `backdrop clear` | Take the backdrop off. | Computer | A setting |
| `media-playlist` | `media-playlist` | The media playlists; with --ids, each one's id. | Computer, Control, Buttons, Room, Read | Nothing |
| `media-playlist play` | `media-playlist play Loop` | Play a media playlist behind the words, or on the Announcements layer when it is set to always play there. | Computer, Control, Buttons, Room | What is on screen or playing |
| `media-playlist stop` | `media-playlist stop` | Stop the media playlist playing. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio play` | `audio play Prelude` | Play a track. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio pause` | `audio pause` | Pause the track, or play it on, as the play/pause button does. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio pause` | `audio pause on` | Pause the track (on), or play it on (off). | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio stop` | `audio stop` | Stop the track. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio volume` | `audio volume 80` | The audio player's volume. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio mute` | `audio mute on` | Mute the audio player, or not. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio next` | `audio next` | The next track. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio previous` | `audio previous` | The track before. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio shuffle` | `audio shuffle on` | Play the tracks in any order, or in order. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio through` | `audio through on` | Play on through the playlist, or stop after each track. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio crossfade` | `audio crossfade 3` | How long one track fades into the next. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio loop` | `audio loop on` | After the last track, the first again, or not. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio seek` | `audio seek 1:23` | Go to a time in the track, or 15 seconds on or back. | Computer, Control, Buttons, Room | What is on screen or playing |
| `audio add` | `audio add prelude.mp3` | Add tracks to the audio player. | Computer | Adds something new |
| `audio playlists` | `audio playlists` | The audio playlists. | Computer, Control, Buttons, Room, Read | Nothing |
| `audio playlist new` | `audio playlist new Walk-in` | A new audio playlist. | Computer, Control, Room | Adds something new |
| `audio playlist delete` | `audio playlist delete Walk-in` | Delete an audio playlist. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `audio playlist use` | `audio playlist use Walk-in` | The audio playlist the Audio tab shows, where Add puts tracks. | Computer, Control, Room (at a Room box) | Adds something new |
| `audio playlist rename` | `audio playlist rename Walk-in to "Walk-in music"` | Rename an audio playlist. | Computer, Control, Room (at a Room box) | Something kept |
| `audio track move` | `audio track move Prelude to 1` | Move a track of the audio playlist shown to another place. | Computer, Control, Room (at a Room box) | Something kept |
| `audio track rename` | `audio track rename Prelude to "Prelude in G"` | Rename a track of the audio playlist shown. | Computer, Control, Room (at a Room box) | Something kept |
| `audio track remove` | `audio track remove Prelude` | Take a track out of the audio playlist shown (the sound file stays). | Computer, Control | Deletes, or takes out of a list |
| `media-playlist new` | `media-playlist new Loop` | A new media playlist. | Computer, Control, Room | Adds something new |
| `media-playlist add` | `media-playlist add 2 3 to Loop` | Add pictures and videos to a media playlist. | Computer, Control, Room | Something kept |
| `media-playlist remove` | `media-playlist remove 2 from Loop` | Take pictures and videos out of a media playlist. | Computer, Control, Room | Deletes, or takes out of a list |
| `media-playlist items` | `media-playlist items Loop` | What is in a media playlist, what is off, and how long each is shown. | Computer, Control, Room, Read | Nothing |
| `media-playlist off` | `media-playlist off 2 in Loop` | Switch items of a media playlist off: it passes over them. | Computer, Control, Room | Something kept |
| `media-playlist on` | `media-playlist on 2 in Loop` | Switch items of a media playlist on again. | Computer, Control, Room | Something kept |
| `media-playlist seconds` | `media-playlist seconds Loop 10` | How long a media playlist shows each picture. | Computer, Control, Room | Something kept |
| `media-playlist item-seconds` | `media-playlist item-seconds 2 in Loop 5` | A picture's or video's own time in a media playlist. | Computer, Control, Room | Something kept |
| `media-playlist announce` | `media-playlist announce Loop on` | Whether a media playlist always plays on the Announcements layer. | Computer, Control, Room | Something kept |
| `media-playlist follow` | `media-playlist follow Loop announcements` | A media playlist follows a folder: what is put in it plays. | Computer | A setting |
| `media-playlist follow` | `media-playlist follow Loop off` | A media playlist stops following its folder. | Computer, Control | A setting |
| `media-playlist delete` | `media-playlist delete Loop --yes` | Delete a media playlist. | Computer, Control | Deletes, or takes out of a list; nothing takes it back |

## Themes

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `themes` | `themes` | The themes; with --ids or --rev, each one's number, id and revision. | Computer, Control, Buttons, Room, Read | Nothing |
| `theme templates` | `theme templates Classic` | A theme's templates. | Computer, Control, Buttons, Room | Nothing |
| `theme main` | `theme main Classic` | The main theme. | Computer, Control | A setting |
| `theme duplicate` | `theme duplicate Classic` | Make a copy of a theme. | Computer, Control, Room | Adds something new |
| `theme rename` | `theme rename Classic to Plain` | Rename a theme. | Computer, Control, Room | Something kept |
| `theme delete` | `theme delete Easter --yes` | Delete a theme. | Computer, Control | Deletes, or takes out of a list; nothing takes it back |
| `theme box` | `theme box Classic Lyrics 1 size=80 x=0` | A template box's look and place. | Computer, Control, Room | Something kept |
| `theme template` | `theme template Classic Lyrics for=songs` | Whether a template is used for songs, for the Bible, both, or neither. | Computer, Control, Room | Something kept |
| `theme template add` | `theme template add Classic` | A template, as the Theme Editor's Add makes it: with the main box of the one it follows. | Computer, Control, Room | Something kept |
| `theme template duplicate` | `theme template duplicate Classic Lyrics` | A copy of a template, after it. | Computer, Control, Room | Something kept |
| `theme template duplicate` | `theme template duplicate Classic Lyrics to Offering` | A copy of a usual template in one of the theme's versions, as the version's Add a Copy Of. | Computer, Control, Room | Something kept |
| `theme template delete` | `theme template delete Classic "Lyrics copy"` | Delete a template at once, as the Theme Editor does; undo puts it back. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `theme template rename` | `theme template rename Classic Lyrics to Words` | Rename a template. | Computer, Control, Room | Something kept |
| `theme template move` | `theme template move Classic Lyrics up` | Move a template up or down the list, or to a place in it. | Computer, Control, Room | Something kept |
| `version list` | `version list` | The theme versions, the themes that have each, and the one on. | Computer, Control, Buttons, Room, Read | Nothing |
| `version add` | `version add Offering to Classic` | Give a theme a version, starting from copies of its templates. | Computer, Control, Room | Adds something new |
| `version rename` | `version rename Offering Giving` | Rename a theme version. | Computer, Control, Room | Something kept |
| `version remove` | `version remove Offering from Classic` | Take a version off a theme. | Computer, Control | Deletes, or takes out of a list |
| `version use` | `version use Offering` | Show every screen in that version, until the next item (with --keep, until switched back). | Computer, Control, Buttons, Room | What is on screen or playing |
| `version off` | `version off` | Back to the usual look. | Computer, Control, Buttons, Room | What is on screen or playing |
| `version keep` | `version keep on` | The version on stays after the next item, or not. | Computer, Control, Buttons, Room | What is on screen or playing |

## Screens

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `screens` | `screens` | Each screen and what it is doing. | Computer, Control, Buttons, Read, Assistants | Nothing |
| `test` | `test bars` | A test pattern on the audience screens, the wall test picture on every screen or one, or none. | Computer, Control, Buttons, Room | What is on screen or playing |
| `identify` | `identify on` | Show each screen's name on it, or stop. | Computer, Control, Buttons, Room | What is on screen or playing |
| `displays` | `displays` | The displays connected now. | Computer, Control, Buttons | Nothing |
| `decklink` | `decklink` | The DeckLink outputs, their formats and keying. | Computer, Control, Buttons | Nothing |
| `screen add` | `screen add audience Main` | A new screen, on a display, in a window, or on a DeckLink output. | Computer, Control | The screens' setup |
| `screen add` | `screen add audience Stream on ndi Stream` | A new screen sent over NDI. | Computer | The screens' setup |
| `screen set` | `screen set Main name=Front` | A screen's settings: its name, output, format, keyer, layers, theme and more. | Computer, Control, Assistants | The screens' setup |
| `screen set` | `screen set Main output=ndi:Stream` | Send a screen over NDI, or rename its NDI output. | Computer | The screens' setup |
| `screen` | `screen Main voxlive off` | Whether a screen shows VoxLive's captions in their place, the short way. | Computer, Control | The screens' setup |
| `screen delete` | `screen delete Stage --yes` | Delete a screen. | Computer, Control | Deletes, or takes out of a list; nothing takes it back |

## Timers

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `timers` | `timers` | The timers. | Computer, Control, Buttons, Room, Read | Nothing |
| `timer start` | `timer start Countdown` | Start a timer. | Computer, Control, Buttons, Room | What is on screen or playing |
| `timer stop` | `timer stop Countdown` | Stop a timer. | Computer, Control, Buttons, Room | What is on screen or playing |
| `timer reset` | `timer reset Countdown` | Set a timer back to its start. | Computer, Control, Buttons, Room | What is on screen or playing |
| `timer new` | `timer new Countdown countdown 5:00` | A new timer: a countdown, to a time of day, or counting up. | Computer, Control, Room | Adds something new |
| `timer set` | `timer set Countdown countdown 10:00` | A timer's kind and time, the days it counts by itself, whether it runs over or clears after zero, or its name. | Computer, Control, Room | Something kept |
| `timer rename` | `timer rename Countdown to Walk-in` | Rename a timer. | Computer, Control, Room | Something kept |
| `timer delete` | `timer delete Countdown` | Delete a timer. | Computer, Control | Deletes, or takes out of a list; undo takes it back |

## Messages

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `messages` | `messages` | The messages. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `message show` | `message show Welcome` | Show a message. | Computer, Control, Buttons, Room, Assistants | What is on screen or playing |
| `message hide` | `message hide` | Take the message that is up off, or that message only. | Computer, Control, Buttons, Room | What is on screen or playing |
| `message new` | `message new Welcome "Welcome, friends"` | A new message. | Computer, Control, Room | Adds something new |
| `message set` | `message set Welcome text=Hello leaves=10` | A message's words, how long it stays, its name, or its look. | Computer, Control, Room | Something kept |
| `message delete` | `message delete Welcome` | Delete a message. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `message show` | `message show --text "Parking lot full"` | Show words once, as Quick message. | Computer, Control, Room, Assistants | What is on screen or playing |

## Props

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `props` | `props` | The props. | Computer, Control, Buttons, Room, Read | Nothing |
| `prop show` | `prop show Logo` | Show a prop. | Computer, Control, Buttons, Room | What is on screen or playing |
| `prop hide` | `prop hide Logo` | Take a prop off. | Computer, Control, Buttons, Room | What is on screen or playing |
| `prop new` | `prop new Logo` | A new prop. | Computer, Control, Room | Adds something new |
| `prop new` | `prop new Logo logo.png` | A new prop showing a picture file. | Computer | Adds something new |
| `prop delete` | `prop delete Logo` | Delete a prop. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `prop rename` | `prop rename Logo to Welcome` | Rename a prop. | Computer, Control, Room | Something kept |
| `prop duplicate` | `prop duplicate Logo` | A copy of a prop, after it. | Computer, Control, Room | Adds something new |
| `prop move` | `prop move Logo up` | Move a prop up or down the list, or to a place in it. | Computer, Control, Room | Something kept |
| `prop set` | `prop set Logo clears=10` | A prop's name, and whether it clears itself after a number of seconds. | Computer, Control, Room | Something kept |
| `prop set` | `prop set Logo picture="Welcome.png"` | A picture from the media bin, which becomes all the prop shows. | Computer, Control, Room | Something kept; undo takes it back |

## Macros

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `macros` | `macros` | The macros. | Computer, Control, Buttons, Room, Read | Nothing |
| `macro new` | `macro new Start` | A new macro. | Computer, Control, Room | Adds something new |
| `macro add` | `macro add Start clear all then show message Welcome` | Add steps to a macro. | Computer, Control, Room | Something kept |
| `macro remove` | `macro remove Start 2` | Take a step out of a macro. | Computer, Control, Room | Something kept |
| `macro delete` | `macro delete Start` | Delete a macro. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `macro step` | `macro step Start 1 clear slide` | A macro's step does something else, at the same point. | Computer, Control, Room | Something kept |
| `macro move` | `macro move Start 2 to 1` | Move a macro's step to another place. | Computer, Control, Room | Something kept |
| `macro startup` | `macro startup Start on` | Run a macro when SoftPresenter opens, or not. | Computer, Control | A setting |
| `macro run` | `macro run Start` | Run a macro. | Computer, Control, Buttons, Room | What is on screen or playing |

## Settings

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `menu` | `menu` | The menu bar's items. | Computer, Control, Buttons, Room | Nothing |
| `voxlive` | `voxlive` | Whether VoxLive is connected, and how many screens it has. | Computer, Control, Buttons, Room | Nothing |
| `voxlive connect` | `voxlive connect` | Connect VoxLive with an API key read from the standard input. | Computer | A key, a password or a sign-in |
| `voxlive look` | `voxlive look 1` | A VoxLive screen's look. | Computer, Control, Buttons, Room | Nothing |
| `voxlive look` | `voxlive look 1 size=48` | Save settings of a VoxLive screen's look to VoxLive. | Computer, Control | A setting |
| `voxlive refresh` | `voxlive refresh` | Find the VoxLive screens again. | Computer, Control, Buttons, Room | What is on screen or playing |
| `voxlive disconnect` | `voxlive disconnect --yes` | Forget VoxLive's key on this computer. | Computer | A setting; nothing takes it back |
| `voxlive retry` | `voxlive retry` | Read the VoxLive key kept on this computer again, when it couldn't be read (Try Again). | Computer | The app or the computer |
| `canva` | `canva` | Canva Sync: signed in or not, the presentation, a sync under way, the last video made. | Computer, Control, Buttons, Room | Nothing |
| `canva sync` | `canva sync` | Fetch a fresh announcements video from Canva now. | Computer, Control, Room | Adds something new |
| `canva stop` | `canva stop` | Stop the sign-in or sync under way; the video in the media bin stays as it was. | Computer, Control | What is on screen or playing |
| `canva connect` | `canva connect` | Sign in to Canva with the integration's client ID and secret, read from the standard input. | Computer | A key, a password or a sign-in |
| `canva import` | `canva import` | Take over the old sync script's sign-in on this computer. | Computer | A key, a password or a sign-in |
| `canva presentation` | `canva presentation https://www.canva.com/design/EXAMPLE/view` | The Canva presentation to make the announcements video from. | Computer | A setting |
| `canva pages` | `canva pages` | The presentation's pages. | Computer, Control, Buttons, Room | Nothing |
| `canva divider` | `canva divider 4` | The divider page: the pages above it go in the video. | Computer, Control | A setting |
| `canva disconnect` | `canva disconnect --yes` | Forget the Canva sign-in on this computer. | Computer | A setting; nothing takes it back |
| `canva retry` | `canva retry` | Read Canva Sync's sign-in kept on this computer again, when the computer wouldn't let it be read. | Computer | The app or the computer |
| `timelychurch` | `timelychurch` | Whether TimelyChurch is connected, to which church, and when it last checked. | Computer | Nothing |
| `timelychurch connect` | `timelychurch connect` | Connect TimelyChurch with a pairing code read from the standard input. | Computer | A key, a password or a sign-in |
| `timelychurch check` | `timelychurch check` | Check TimelyChurch for changes now. | Computer | Adds something new |
| `timelychurch services` | `timelychurch services` | The playlists made from TimelyChurch's services. | Computer | Nothing |
| `timelychurch newer` | `timelychurch newer` | What TimelyChurch has newer, waiting. | Computer | Nothing |
| `timelychurch use-newer` | `timelychurch use-newer "Amazing Grace"` | Take TimelyChurch's newer version of a song or playlist. | Computer | Something kept |
| `timelychurch keep-mine` | `timelychurch keep-mine "Amazing Grace"` | Keep your version of a song, not TimelyChurch's newer one. | Computer | Something kept |
| `timelychurch disconnect` | `timelychurch disconnect --yes` | Forget the TimelyChurch connection on this computer. | Computer | A setting; nothing takes it back |
| `mixer` | `mixer` | The sound desk: who holds its control connection, and each channel's mute and level. | Computer, Control, Buttons, Assistants | Nothing |
| `mixer connect` | `mixer connect 192.168.1.20` | Hold the desk's control connection, now and at each start. | Computer | A setting |
| `mixer disconnect` | `mixer disconnect --yes` | Let the desk's control connection go, and stay off; its address is kept. | Computer | A setting |
| `mixer mute` | `mixer mute 1` | Mute one channel or several, together or not at all. | Computer, Control, Buttons, Assistants | What is on screen or playing |
| `mixer unmute` | `mixer unmute 1` | Unmute one channel or several, together or not at all. | Computer, Control, Buttons, Assistants | What is on screen or playing |
| `mixer toggle` | `mixer toggle 1` | Turn a mute that has been read the other way round. | Computer | What is on screen or playing |
| `mixer level` | `mixer level 1 0` | A level, in dB or a step up or down, never above the ceiling. | Computer | What is on screen or playing |
| `mixer pan` | `mixer pan 1 main left` | Where a channel sits between left and right in a mix. | Computer | What is on screen or playing |
| `mixer softkey` | `mixer softkey 1` | Press one of the desk's soft keys. | Computer | What is on screen or playing |
| `mixer scene` | `mixer scene 3 --yes` | Recall one of the desk's scenes. | Computer | What is on screen or playing; nothing takes it back |
| `mixer allow` | `mixer allow mutes on` | Whether a kind of change may be sent to the desk at all. | Computer | A setting |
| `mixer ceiling` | `mixer ceiling` | The highest level ever sent to the desk. | Computer | Nothing |
| `mixer ceiling` | `mixer ceiling -6` | Set the highest level ever sent to the desk. | Computer | A setting |
| `mixer automation` | `mixer automation on` | Whether rules and macros may mute and unmute by themselves, kept. | Computer | A setting |
| `mixer follow` | `mixer follow` | The follow rule: which camera opens which mics. | Computer | Nothing |
| `mixer follow` | `mixer follow 1 unmute 1 2 mute 3` | When the switcher puts a camera on program, unmute these channels and mute those. | Computer | A setting |
| `mixer follow` | `mixer follow 1 off` | Take a camera's row out of the follow rule. | Computer | A setting |
| `mixer follow clear` | `mixer follow clear` | Take every camera's row out of the follow rule. | Computer | A setting |
| `mixer name` | `mixer name 1 Pastor` | A strip's name, as buttons and pages show it; none without one. | Computer | A setting |
| `mixer link` | `mixer link` | The stereo-linked pairs, as set to match the desk. | Computer | Nothing |
| `mixer link` | `mixer link 7` | Link a strip and the next as a stereo pair, or unlink them, to match the desk. | Computer | A setting |
| `atem` | `atem` | The video switcher: program and preview, its keyers, and whether it streams and records. | Computer | Nothing |
| `atem connect` | `atem connect 192.168.1.240` | Connect to the switcher, now and at each start; it is only read until an action is allowed. | Computer | A setting |
| `atem` | `atem off` | Connect to nothing, keeping its address, or connect again. | Computer | A setting |
| `atem disconnect` | `atem disconnect` | Disconnect from the switcher and forget its address. | Computer | A setting |
| `atem check` | `atem check` | Whether the switcher's video standard and keyer suit SoftPresenter's fill and key. | Computer | Nothing |
| `atem allow` | `atem allow cut` | Allow kinds of action to be sent to the switcher. | Computer | A setting |
| `atem forbid` | `atem forbid stream record` | Stop kinds of action being sent to the switcher. | Computer | A setting |
| `atem keyer` | `atem keyer fill 7 key 8` | Which of the switcher's inputs take SoftPresenter's fill and key. | Computer | A setting |
| `atem cut` | `atem cut` | Take preview to program at once. | Computer | What is on screen or playing |
| `atem auto` | `atem auto` | Take preview to program with the switcher's transition. | Computer | What is on screen or playing |
| `atem program` | `atem program 2` | Put an input on program, by its number or name. | Computer | What is on screen or playing |
| `atem preview` | `atem preview 3` | Put an input on preview, by its number or name. | Computer | What is on screen or playing |
| `atem dsk` | `atem dsk on` | A downstream keyer on or off air at once, or with its transition. | Computer | What is on screen or playing |
| `atem dsk` | `atem dsk tie on` | Whether a downstream keyer goes on and off with the next transition. | Computer | What is on screen or playing |
| `atem dsk` | `atem dsk fill 7` | Where a downstream keyer's fill or key comes from. | Computer | A setting |
| `atem dsk` | `atem dsk premultiplied on` | Whether a downstream keyer's key is premultiplied. | Computer | A setting |
| `atem usk` | `atem usk on` | An upstream keyer on or off air. | Computer | What is on screen or playing |
| `atem macro run` | `atem macro run 3` | Run one of the switcher's macros, by its name or number. | Computer | What is on screen or playing |
| `atem macro stop` | `atem macro stop` | Stop the switcher's macro that is running. | Computer | What is on screen or playing |
| `atem label` | `atem label 1 Pulpit` | An input's name on the switcher, and its short name. | Computer | A setting |
| `atem stream` | `atem stream start` | Start or stop the switcher's stream. | Computer | What is on screen or playing |
| `atem record` | `atem record start` | Start or stop the switcher's recording. | Computer | What is on screen or playing |
| `atem audio` | `atem audio` | Each input's sound in the switcher's mixer: off, on or following the video, and its fader. | Computer | Nothing |
| `atem audio` | `atem audio 7 on` | An input's sound on or off in the switcher's mixer, or following the video (AFV). | Computer | What is on screen or playing |
| `deck` | `deck` | The Stream Decks plugged in, and every page's keys with what each does. | Computer, Control, Buttons | Nothing |
| `deck page` | `deck page next` | Turn the decks' page: the next, the one before, or one by number or name. | Computer, Control, Buttons | What is on screen or playing |
| `deck set` | `deck set 1 9 Lower --color #112233 --do prop show Logo --when-on prop hide Logo` | A key's words, its colour, what lights it and what a press does. | Computer, Control | Something kept |
| `deck set` | `deck set 1 9 Logo --picture logo.png` | A key with a picture file. | Computer | Something kept |
| `deck clear` | `deck clear 1 9` | Empty a key. | Computer, Control | Deletes, or takes out of a list; nothing takes it back |
| `deck clear` | `deck clear` | Build the pages from the show again, in place of the keys set. | Computer, Control | Deletes, or takes out of a list; nothing takes it back |
| `deck brightness` | `deck brightness 40` | How bright the keys are. | Computer, Control | A setting |
| `deck` | `deck on` | Use a deck, or leave it alone for another program, kept. | Computer | A setting |
| `catalog download` | `catalog download en` | Download a language of the catalog. | Computer | Adds something new |
| `catalog check` | `catalog check` | Ask the catalog's source now whether the languages here changed. | Computer | Adds something new |
| `catalog remove` | `catalog remove en --yes` | Take a language of the catalog off this computer. | Computer | Deletes, or takes out of a list; nothing takes it back |
| `catalog sizes` | `catalog sizes` | Songs, download size and room on disk, per language. | Computer | Nothing |
| `songbooks` | `songbooks` | Every free songbook offered: language, songs, size, installed or not. | Computer, Control, Buttons, Room | Nothing |
| `songbook install` | `songbook install Hymnal` | Download a free songbook and bring its songs into a library of its own. | Computer | Adds something new |
| `songbook remove` | `songbook remove Hymnal --yes` | Take a free songbook's songs back out, but those changed or used. | Computer | Deletes, or takes out of a list; nothing takes it back |
| `settings` | `settings` | The choices kept between runs. | Computer, Control, Buttons, Room | Nothing |
| `groups` | `groups` | Each group's colour, and the letter key that jumps to it. | Computer, Control, Buttons, Room, Read | Nothing |
| `settings set` | `settings set transition=fade:1` | Set choices kept between runs: transitions, the copyright line, the end mark, the view. | Computer, Control | A setting |
| `settings set` | `settings set language=de` | The app's own language. | Computer | A setting |
| `settings set` | `settings set start_at_login=on` | Whether the computer opens SoftPresenter when someone signs in to it. | Computer | The app or the computer |
| `keys` | `keys` | Every show key and what it does, the key layout and how a click shows a slide. | Computer, Control, Buttons | Nothing |
| `keys set` | `keys set esc clear_slide` | What a key that runs the show does. | Computer, Control | A setting |
| `keys add` | `keys add b` | A key added to the list, doing nothing until it is set. | Computer, Control | A setting |
| `keys remove` | `keys remove b` | A key added, taken out of the list. | Computer, Control | A setting |
| `keys reset` | `keys reset` | Every key back to what the key layout gives it, and the keys added out. | Computer, Control | A setting |
| `keys layout` | `keys layout alternative` | The key layout: every row does what it gives it; the keys added stay. | Computer, Control | A setting |
| `keys click` | `keys click double` | What puts a slide on screen with the pointer: one click, or a double-click. | Computer, Control | A setting |
| `ndi status` | `ndi status` | NDI on this computer: whether it is installed, its version, and whether a newer one may be available. | Computer | Nothing |
| `help` | `help` | The help, or the help for one command. | Computer, Control, Buttons, Room, Read | Nothing |
| `menu` | `menu ShowLiveSong` | Choose a menu bar item, as a click on it does. | Computer | The app or the computer |
| `front` | `front` | Bring the window to the front, restored if it was minimised. | Computer | The app or the computer |
| `notices` | `notices` | The notices: information, trouble and questions, each with its answers. | Computer, Control, Buttons, Room, Read | Nothing |
| `notices answer` | `notices answer 1 outside:reload` | Answer a question, as its button does. | Computer, Control, Room | Something kept |
| `notices answer` | `notices answer 1 mirror:allow` | Let a device show its screen, or not, as the question's button does. | Computer, Control (at a Room box), Room (at a Room box) | A setting |
| `notices answer` | `notices answer 1 keychain:try-again` | Read the saved sign-ins macOS kept from SoftPresenter again, as the entry's Try Again does. | Computer | The app or the computer |
| `notices answer` | `notices answer 1 camera:settings` | Open the computer's camera settings, or restart SoftPresenter, as the notice's keys do. | Computer | The app or the computer |
| `notices answer` | `notices answer 1 reports:on` | Send anonymous reports, or not, as the question's button does. | Computer | A setting |
| `notices answer` | `notices answer 1 agent:allow` | Allow an AI assistant's command that waits on a yes in the window, or not, as the question's button does. | Computer | A setting |
| `notices answer` | `notices answer 1 copies:copy` | Copy the many pictures and videos added from a drive into the library, or leave them there. | Computer, Control | Something kept |
| `notices seen` | `notices seen` | Mark every notice seen, as closing the list does. | Computer, Control, Room | What is on screen or playing |
| `notices clear` | `notices clear` | Clear the notices; a question stays until it is answered. | Computer, Control, Room | What is on screen or playing |
| `reports` | `reports` | Whether anonymous reports are on, and how many have gone this run. | Computer | Nothing |
| `reports show` | `reports show` | The next regular report, as it stands now. | Computer | Nothing |
| `reports` | `reports on` | Switch anonymous reports on or off; off deletes what was waiting. | Computer | A setting |
| `reports reset-id` | `reports reset-id` | A new random anonymous id. | Computer | A setting; nothing takes it back |
| `mirror` | `mirror` | AirPlay: on or off, the name devices see, who is showing a screen, who waits. | Computer, Admin (at a Room box) | Nothing |
| `mirror` | `mirror on` | Start receiving screens, or stop. | Computer, Admin (at a Room box) | A setting |
| `mirror name` | `mirror name Sanctuary` | The name devices see. | Computer | A setting |
| `mirror ask` | `mirror ask on` | Ask before each device is let in, or not. | Computer | A setting |
| `mirror allow` | `mirror allow` | Let a device that is waiting in. | Computer | A setting |
| `mirror deny` | `mirror deny` | Turn a device that is waiting away. | Computer | A setting |
| `mirror stop` | `mirror stop` | End the screen being shown now. | Computer | What is on screen or playing |
| `mcp` | `mcp` | The MCP server an assistant starts. | Computer | The app or the computer |
| `mcp status` | `mcp status` | The assistants' switches, and which assistant apps here have SoftPresenter. | Computer | Nothing |
| `mcp connect` | `mcp connect code` | Add SoftPresenter to an assistant app. | Computer | The app or the computer |
| `mcp disconnect` | `mcp disconnect code` | Take SoftPresenter out of an assistant app. | Computer | The app or the computer |
| `agents log` | `agents log` | What AI assistants changed, and what they were refused, from the data folder's log. | Computer | Nothing |
| `agents` | `agents` | AI assistants: the level, Hold and Live lock, the sessions now, and whose changes the history keeps. | Computer | Nothing |
| `agents hold` | `agents hold on` | Refuse AI assistants' commands that put something on the screens, move on, take it off or delete something, or not. | Computer | A setting |
| `agents live-lock` | `agents live-lock on` | Ask in the window before each AI assistant's change to what is on the screens, or not. | Computer | A setting |
| `agents stop` | `agents stop` | End full control for every AI assistant, as Stop assistants does. | Computer | A setting |
| `agents undo` | `agents undo 0a1b2c3d4e5f6071` | Take back one assistant session's changes, newest first, as far as nobody changed the same things since. | Computer | Something kept; nothing takes it back |

## Stage

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `stage message` | `stage message "Two minutes"` | Words for the stage screens only. | Computer, Control, Buttons, Room | What is on screen or playing |
| `stage message clear` | `stage message clear` | Take the stage screens' words off. | Computer, Control, Buttons, Room | What is on screen or playing |
| `stage layouts` | `stage layouts` | The stage layouts. | Computer, Control, Buttons, Room | Nothing |
| `stage layout` | `stage layout Stage Lyrics` | Which layout a stage screen shows. | Computer, Control, Buttons, Room | What is on screen or playing |
| `stage objects` | `stage objects Lyrics` | A stage layout's objects, what each shows and where. | Computer, Control, Buttons, Room | Nothing |
| `stage picture` | `stage picture Lyrics main` | A picture of what an audience screen shows, live, on a stage layout. | Computer, Control, Room | Something kept |
| `stage frame` | `stage frame Lyrics 1 x=0 y=0 w=960 h=540` | Where one of a stage layout's objects sits. | Computer, Control, Room | Something kept |
| `stage layout new` | `stage layout new` | A stage layout, as the Stage editor's New makes it. | Computer, Control, Room | Something kept |
| `stage layout duplicate` | `stage layout duplicate Lyrics` | A copy of a stage layout, after it. | Computer, Control, Room | Something kept |
| `stage layout delete` | `stage layout delete Band` | Delete a stage layout at once, as the Stage editor does; undo puts it back. | Computer, Control | Deletes, or takes out of a list; undo takes it back |
| `stage layout rename` | `stage layout rename Lyrics to Words` | Rename a stage layout. | Computer, Control, Room | Something kept |
| `stage layout move` | `stage layout move Band up` | Move a stage layout up or down the list, or to a place in it. | Computer, Control, Room | Something kept |

## Values

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `values` | `values` | Every live value and what it holds. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `value list` | `value list` | The same. | Computer, Control, Buttons, Read, Assistants | Nothing |
| `value add` | `value add Offering kind=number prefix=$` | A new live value: text, a number, a picture, a record or a list. | Computer | Adds something new |
| `value edit` | `value edit Offering decimals=2` | A live value's settings, or its name. | Computer | Something kept |
| `value set` | `value set fundraiser.raised 15200` | What a live value, or a part of one, holds. | Computer, Control, Buttons, Assistants | What is on screen or playing |
| `value set-many` | `value set-many '{"fundraiser.raised":15200,"needs.current":2}'` | Several live values at once, from one JSON object: all of them or none. | Computer, Control, Buttons | What is on screen or playing |
| `value clear` | `value clear Offering` | Empty a live value, or a part of one. | Computer, Control, Buttons, Assistants | What is on screen or playing |
| `value next` | `value next needs` | Show a list's next item. | Computer, Control, Buttons | What is on screen or playing |
| `value prev` | `value prev needs` | Show a list's item before. | Computer, Control, Buttons | What is on screen or playing |
| `value current` | `value current needs 3` | Show a list's item by its number. | Computer, Control, Buttons | What is on screen or playing |
| `value remove` | `value remove Offering` | Remove a live value. | Computer | Deletes, or takes out of a list; undo takes it back |
| `sources` | `sources` | Each source of live values and how it is doing. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `source list` | `source list` | The same. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `source add` | `source add feed fetch https://example.org/total.json --every 30 --map total=fundraiser.raised` | A new source: an address or file read for live values. | Computer | Adds something new |
| `source edit` | `source edit feed --every 60` | A source's settings. | Computer | Something kept |
| `source remove` | `source remove feed` | Remove a source; its values keep what they last showed. | Computer | Deletes, or takes out of a list; nothing takes it back |
| `source pause` | `source pause feed` | Pause a source: its values change no more, and one set to hide or change once stale does so. | Computer | A setting |
| `source resume` | `source resume feed` | Run a paused source again. | Computer | A setting |
| `source test` | `source test feed` | What a source gives now; nothing changes. | Computer | Nothing |
| `source test` | `source test feed fetch https://example.org/total.json` | What an address would give as a source; nothing changes. | Computer | Nothing |
| `outputs` | `outputs` | Where what is on screen is sent as it changes, and how each output is doing. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `output list` | `output list` | The same. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `output add osc` | `output add osc 192.168.1.20:8000 --keys song,slide --rate 10` | A new output sending what is on screen over OSC. | Computer, Admin | Adds something new |
| `output add files` | `output add files /Volumes/Graphics/now` | A new output writing what is on screen to text files in a folder. | Computer | Adds something new |
| `output add webhook` | `output add webhook https://hooks.example.org/now --events slide.changed` | A new output posting events to a web address; its secret is shown once. | Computer, Admin | Adds something new |
| `output set` | `output set osc-1 rate=5` | An output's settings. | Computer, Admin | Something kept |
| `output remove` | `output remove webhook-1` | Remove an output. | Computer, Admin | Deletes, or takes out of a list; nothing takes it back |
| `output pause` | `output pause osc-1` | Pause an output; it sends nothing until it is resumed. | Computer, Admin | A setting |
| `output resume` | `output resume osc-1` | Send through a paused output again. | Computer, Admin | A setting |
| `output test` | `output test webhook-1` | Send one sample through an output now and say what happened. | Computer, Admin | The screens' setup |
| `prop link` | `prop link Fundraiser Raised fields` | What live values change on one of a prop's objects. | Computer, Control | Something kept; undo takes it back |
| `theme link` | `theme link Evening Lyrics Total fields` | What live values change on one of a template's own objects. | Computer, Control | Something kept |
| `slide link` | `slide link Fundraiser 1 Total fields` | What live values change on an object of a slide, or on every slide. | Computer, Control, Room | Something kept; undo takes it back |

## Bible

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `bible` | `bible "John 3:16"` | Look a passage up on the Bible page, and put its first verse on screen with --show. | Computer, Control, Buttons, Room, Assistants | What is on screen or playing |
| `bible` | `bible "John 3:16" --add` | Look a passage up and put it in a playlist, as Add to does. | Computer, Control, Room | Adds something new |
| `bible text` | `bible text "John 3:16"` | A passage's verses in the page's translations, leaving the page as it is. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `bible search` | `bible search "living water"` | Verses with those words, in the first translation. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `bible rows` | `bible rows` | The translations the Bible page shows, first to last. | Computer, Control, Room | Nothing |
| `bible rows` | `bible rows ASV WEB` | The translations the Bible page shows. | Computer, Control | A setting |
| `bible options` | `bible options` | The Bible page's options. | Computer, Control, Room | Nothing |
| `bible options` | `bible options verses=on reference=passage` | The Bible page's options: verse numbers, breaks, translation names, the reference. | Computer, Control | A setting |
| `bible history` | `bible history` | The passages looked up. | Computer, Control, Buttons, Room | Nothing |
| `bible view` | `bible view` | Whether the Bible page shows the chapter as a page or the slides. | Computer, Control, Room | Nothing |
| `bible view` | `bible view page` | Show the chapter as a page to read, or the passage's slides. | Computer, Control | A setting |
| `bible books` | `bible books` | Whether the Bible page offers the books as a keypad or as lists. | Computer, Control, Room | Nothing |
| `bible books` | `bible books lists` | Offer the books as a keypad, or as lists. | Computer, Control | A setting |
| `bible language` | `bible language` | The language the operator reads the Bible page in. | Computer, Control | Nothing |
| `bible language` | `bible language en` | The language the operator reads the Bible page in (never the slides). | Computer, Control | A setting |
| `bibles` | `bibles` | The Bibles installed, and those offered to download. | Computer, Control, Buttons, Room, Read, Assistants | Nothing |
| `bible install` | `bible install ASV` | Download and install a Bible SoftPresenter offers. | Computer, Control, Room, Assistants | Adds something new |
| `bible install` | `bible install web.spb` | Install a Bible from a file. | Computer | Adds something new |
| `bible remove` | `bible remove ASV --yes` | Remove a Bible. | Computer, Control | Deletes, or takes out of a list; nothing takes it back |

## Import

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `song import` | `song import hymns.txt` | Import songs from files, or folders as libraries. | Computer | Adds something new |
| `song import` | `song import hymns.txt --playlist Sunday at 2` | Import into a playlist too, at a place; slides made from a file with a name and theme. | Computer | Adds something new |
| `songs report` | `songs report` | Song use totals for inclusive dates. | Computer, Control, Room, Assistants | Nothing |
| `songs find` | `songs find` | Look for songbooks, libraries and song files on this computer; nothing comes in. | Computer | Nothing |
| `songs find` | `songs find --import 1 2` | Bring in the new songs of those found, each into a library of its name. | Computer | Adds something new |
| `songs find` | `songs find --report` | What the last import of songs found brought, what to look at and what stayed behind. | Computer | Nothing |
| `songs find` | `songs find --undo` | Take that import back: the songs nobody changed or used since. | Computer | Deletes, or takes out of a list |
| `song reload` | `song reload "Amazing Grace"` | Read a song again from its file, if changed outside the app. | Computer, Control, Room | Something kept |
| `song reload` | `song reload` | Read every song again from its file, and the songs put in the Songs folder. | Computer | Something kept |
| `song keep` | `song keep "Amazing Grace"` | Save SoftPresenter's version over a file changed outside it. | Computer, Control, Room | Something kept; nothing takes it back |
| `song export` | `song export "Amazing Grace" --to grace.sppack` | A song pack of songs, and a playlist, to open on another computer; --without leaves songs out. | Computer | Adds something new |
| `song import` | `song import grace.sppack --keep-both` | A song pack's songs; ones already here are skipped unless told, and --without leaves songs out. | Computer | Adds something new |
| `job` | `job 1` | How a job is going, or how it went. | Computer, Control, Buttons, Room, Assistants | Nothing |
| `song import` | `song import talk.pptx` | A presentation as editable slides, or as pictures of its slides. | Computer | Adds something new |

## Updates

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `update` | `update` | What the last check for a newer version found, and when. | Computer | Nothing |
| `update check` | `update check` | Ask now whether there is a newer version, and wait for the answer. | Computer | The app or the computer |
| `update install` | `update install` | Put the version ready in and start again (Update and Restart); refused while anything is on the screens. | Computer | The app or the computer; nothing takes it back |
| `update agree` | `update agree` | Say yes to the version ready, so it goes in at quit (Update When I Quit), or take it back. | Computer | The app or the computer |
| `update cancel` | `update cancel` | Stop the download under way and delete what came down. | Computer | The app or the computer |
| `update daily` | `update daily on` | Check for a newer version once a day by itself, or only when asked. | Computer | A setting |
| `update copies` | `update copies` | The copies of the songs, playlists, themes and settings made before updates, numbered, newest first. | Computer | Nothing |
| `update put-back` | `update put-back 1 --yes` | Put one of those copies back and start again, everything as it is now copied first; refused while anything is on the screens. | Computer | The app or the computer |
| `update go-back` | `update go-back --yes` | Put the version before this one back in and start again, the songs and settings staying; refused while anything is on the screens. | Computer | The app or the computer |

## Remote

| Command | For example | What it does | Who may send it | What it changes |
|---|---|---|---|---|
| `remote` | `remote` | Remote Control: on or off, its address, the pages connected and the devices remembered. | Computer | Nothing |
| `remote` | `remote on` | Listen for remote pages, or stop. | Computer | A setting |
| `remote password` | `remote password` | Set the password, read from the standard input; every device remembered is forgotten. | Computer | A key, a password or a sign-in; nothing takes it back |
| `remote port` | `remote port 4316` | The port Remote Control listens on. | Computer | A setting |
| `remote listen` | `remote listen this-computer` | Listen on this computer only, or on every network it is on. | Computer | A setting |
| `remote forget` | `remote forget all` | Forget a device, or all of them: it signs in again. | Computer | Deletes, or takes out of a list; nothing takes it back |
| `remote disconnect` | `remote disconnect 1` | Close a page's connection; its device stays remembered. | Computer | A setting |
| `remote certificate new` | `remote certificate new` | Make a new certificate with a new key: devices see a new fingerprint and the browser's warning again. | Computer | A setting; nothing takes it back |
| `remote pair` | `remote pair` | A one-time code, for two minutes, a program types in to run the show. | Computer | A setting |
| `remote pair` | `remote pair --read` | A one-time code, for two minutes, for a program that only reads. | Computer | A setting |
| `remote pair` | `remote pair --main` | At a SoftPresenter Room box: a one-time code and key check for a main computer to attach with. | Computer | A setting |
| `remote pair off` | `remote pair off` | Close the pairing open. | Computer | A setting |
| `remote overlays` | `remote overlays` | Where the overlay pages are, on this computer and over Remote Control, and how many read now. | Computer | Nothing |
| `remote overlays` | `remote overlays on` | Switch the overlay pages' own listener on this computer on or off; kept across restarts. | Computer | A setting |
| `remote overlays port` | `remote overlays port 4317` | The port the overlay pages' listener uses on this computer. | Computer | A setting |
| `remote overlays pair` | `remote overlays pair` | A one-time code, for two minutes, for a browser source on another computer; it only reads. | Computer | A setting |
| `remote overlays pair off` | `remote overlays pair off` | Close the pairing opened for an overlay. | Computer | A setting |
| `remote overlays logo` | `remote overlays logo /Users/Shared/logo.png` | The picture the corner mark shows: a PNG, JPEG or WebP of 2 MB at most, copied in. | Computer | A setting |
| `remote overlays logo off` | `remote overlays logo off` | Take the corner mark's picture away. | Computer | A setting; nothing takes it back |
| `remote overlays custom` | `remote overlays custom` | Where your own overlay pages go, and those there, each with its address. | Computer | Nothing |
| `remote overlays custom example` | `remote overlays custom example` | Write a small example page among your own overlay pages to start from, never over a file. | Computer | A setting |
| `room` | `room` | Each room attached: connected or not, and what it last applied. | Computer | Nothing |
| `room attach` | `room attach 192.168.1.50:4316 --code 123456 --check 3FA2-0B1C-9D4E-77AA` | Attach a SoftPresenter Room box once; it follows this computer's screens whenever both are on. | Computer | A setting |
| `room release` | `room release Hall` | Let go of a room: it keeps its picture, and its phone may run it, until this computer takes control again. | Computer | A setting |
| `room take` | `room take Hall` | Take control of a room let go: it follows this computer's screens again. | Computer | A setting |
| `room detach` | `room detach Hall` | Let a room go; the box forgets this computer if it is connected. | Computer | A setting; nothing takes it back |
| `room main` | `room main` | At a Room box: the main computer paired with it, and whether it follows it. | Computer, Admin | Nothing |
| `room main disconnect` | `room main disconnect` | At a Room box: stop following the main computer and show the box's own screens; it stays paired. | Computer, Admin | A setting |
| `room main connect` | `room main connect` | At a Room box: let it follow its main computer again. | Computer, Admin | A setting |
