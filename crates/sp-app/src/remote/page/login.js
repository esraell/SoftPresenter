// Signs this device in with the password; the computer answers with a cookie this page can't
// read, and the device is remembered.
"use strict";
'use strict';
// The remote page's words in the app's languages: built by translation-review/es/build-remote-table.js from the app's
// own tables (crates/sp-app/locales) and remote-map.json. Don't edit by hand: rebuild. Read by remote-lang.js.
const REMOTE_WORDS = {
 "de": {
  "exact": {
   "+1 s": "+1 s",
   "+10 s": "+10 s",
   "−1 s": "−1 s",
   "−10 s": "−10 s",
   "1 song": "1 Lied",
   "A Bible passage…": "Bibelstelle…",
   "A header…": "Überschrift…",
   "A Library Folder…": "Bibliotheksordner…",
   "A media playlist": "Medienliste",
   "A note for the people on stage": "Eine Notiz für die Leute auf der Bühne",
   "A picture": "Ein Bild",
   "A picture or video": "Bild oder Video",
   "A placeholder…": "Platzhalter…",
   "A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.": "Ein Ablauf ist das Programm eines Gottesdienstes: Lieder, Bibelstellen, Bilder und Videos in der Reihenfolge, in der sie drankommen.",
   "A question is waiting: click to answer it": "Eine Frage wartet: Klicke, um sie zu beantworten",
   "a service, in order": "ein Gottesdienst, der Reihe nach",
   "A small tag beside each button with its key. Also in Settings › Keys.": "Ein kleines Schild neben jeder Schaltfläche mit ihrer Taste. Auch unter Einstellungen › Tasten.",
   "A Song Bundle…": "Liedbündel…",
   "A song…": "Lied…",
   "A Table": "Tabelle",
   "A video": "Ein Video",
   "A video that plays again from its start": "Ein Video, das wieder von vorn beginnt",
   "A–Z": "A–Z",
   "Actions": "Aktionen",
   "Add a Bible passage": "Bibelstelle hinzufügen",
   "Add a header": "Überschrift hinzufügen",
   "Add a live video input: a camera or computer sending over NDI, or an iPhone, iPad or Mac screen": "Eine Live-Quelle hinzufügen: eine Kamera oder einen Computer, der über NDI sendet, oder den Bildschirm eines iPhone, iPad oder Mac",
   "Add a song": "Lied hinzufügen",
   "Add a track to this playlist": "Füge dieser Liste einen Track hinzu",
   "Add a video input": "Videoeingang hinzufügen",
   "Add Media": "+ Medien",
   "Add pictures or videos": "Bilder oder Videos hinzufügen",
   "Add pictures or videos from this computer": "Bilder oder Videos von diesem Computer hinzufügen",
   "Add pictures or videos to show behind the words": "Füge Bilder oder Videos hinzu, die hinter dem Text gezeigt werden",
   "Add Slide": "Folie hinzufügen",
   "Add songs": "Lieder hinzufügen",
   "Add the Sample Backgrounds": "Beispielhintergründe hinzufügen",
   "Add to playlist": "Zum Ablauf hinzufügen",
   "Add to Playlist": "Zu einem Ablauf hinzufügen",
   "Add tracks": "Tracks hinzufügen",
   "Add Video Input": "+ Videoeingang",
   "Adding music is done at the computer for now.": "Musik wird vorerst am Computer hinzugefügt.",
   "Adding pictures and videos from here comes with the next step. Add them at the computer for now.": "Bilder und Videos von hier aus hinzufügen kommt mit dem nächsten Schritt. Füge sie vorerst am Computer hinzu.",
   "Advanced": {
    "in": [
     [
      ".st-navg",
      "Erweitert"
     ]
    ],
    "else": "Mehr"
   },
   "All Media": "Alle Medien",
   "All slides": "Alle Folien",
   "All verses": "Alle Verse",
   "All Songs": "Alle Lieder",
   "Also on screen:": "Außerdem live:",
   "An empty place": "Ein Platzhalter",
   "Announce": "Ankündigungen",
   "Another…": "Anderer …",
   "Arrangement": "Arrangement: die Teile des Lieds in anderer Reihenfolge spielen",
   "Artist": "Interpret",
   "As listed": "Original",
   "At the end": "Am ende",
   "At the end of a song, Next": "Am Liedende: „Weiter“",
   "Audience": "Saal",
   "Audience screens on or off (⇧⌘1)": "Bildschirme im Saal ein- oder ausschalten (⇧⌘1)",
   "Audience screens, stage screens, on or off": "Bildschirme im Saal, Bildschirme auf der Bühne ein- oder ausschalten",
   "Audio": "Audio",
   "Audio playlist": "Audioliste",
   "Author": "Autor",
   "Back 15 seconds": "15 Sekunden zurück",
   "Back to Screen": "Zurück zum Bildschirm",
   "Back to Service": "Zurück zum Ablauf",
   "Back to where the video starts": "Zurück an den Beginn des Videos",
   "Bible": "Bibel",
   "Bible, too (Bold while editing a slide)": "Auch Bibel (beim Bearbeiten einer Folie: Fett)",
   "Bibles": "Bibeln",
   "Blinds": "Jalousie",
   "Built in": "Mitgeliefert",
   "Built-in": "Standard",
   "Cancel": "Abbrechen",
   "CCLI Song #": "CCLI-Liednummer",
   "Change it": "Ändern",
   "Changing things": "Ändern",
   "Checkerboard": "Schachbrett",
   "Choose": "Wählen",
   "Choose a library or playlist (⌘P)": "Ablauf oder Bibliothek wählen (⌘P)",
   "Choose a song…": "Lied wählen…",
   "Choose which media the strip shows": "Wähle, welche Medien die Leiste zeigt",
   "Choosing from the menu bar is done at the computer, not from the remote page.": "Punkte in der Menüleiste wählst du am Computer, nicht über die Fernsteuerung.",
   "Choosing the stage layouts": "Die Auswahl der Bühnenlayouts",
   "Chorus": "Refrain",
   "Clear": {
    "in": [
     [
      ".vd",
      "Aus"
     ]
    ],
    "else": "Ausblenden"
   },
   "CLEAR": {
    "in": [
     [
      ".video-points",
      "AUSBLENDEN"
     ]
    ],
    "else": "LEER"
   },
   "Clear All": "Alles ausblenden",
   "Clear everything": "Alles ausblenden",
   "Clear from the screen": "Vom Bildschirm nehmen",
   "Clear it": "Ausblenden",
   "Clear the slide, media, props, audio or messages: the layer keys under the preview": "Folie, Medien, Grafiken, Audio oder Nachrichten ausblenden: die Ebenentasten unter der Vorschau",
   "Clearing": "Ausblenden",
   "Click to show it": "Zum Zeigen klicken",
   "Clock": "Uhr",
   "Close": "Schließen",
   "Colour bars": "Farbbalken",
   "comes to the remote page with the next step. Use the computer for now.": "kommt mit dem nächsten Schritt auf die Fernsteuerungsseite. Nutze vorerst den Computer.",
   "Connect": "Verbinden",
   "Connect Again": "Wieder verbinden",
   "Connected": "Verbunden",
   "Connecting…": "Wird verbunden…",
   "Continuous": "Durchgehend",
   "Controls": "Steuerung",
   "Copy": "Kopieren",
   "Copy Style": "Stil kopieren",
   "Copy, cut, paste the picked slides (objects in Edit)": "Ausgewählte Folien kopieren, ausschneiden, einfügen (im Editor: Objekte)",
   "Could not sign in.": "Die Anmeldung hat nicht geklappt.",
   "Crossfade": "Überblenden",
   "Cut": {
    "in": [
     [
      "#foot",
      "Schnitt"
     ]
    ],
    "else": "Ausschneiden"
   },
   "Delete": {
    "in": [
     [
      ".ui-keys",
      "Entf"
     ]
    ],
    "else": "Löschen"
   },
   "Delete Song from Library…": "Lied aus der Bibliothek löschen…",
   "Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist’s items); songs in a library, pictures in the bin and screens ask first": "Ausgewähltes löschen: Was „Widerrufen“ zurückholt, ist sofort weg (Einträge im Ablauf, Folien, Einträge einer Medienliste); bei Liedern in einer Bibliothek, Bildern in der Mediathek und Bildschirmen wird erst nachgefragt",
   "Delete…": "Löschen…",
   "Details": "Details: Autor, Verlag und CCLI-Nummer des Lieds",
   "Disable": "Folie deaktivieren",
   "Disconnected at the computer: click to connect again": "Am Computer getrennt: Klick, um wieder zu verbinden",
   "Disconnected at the computer.": "Am Computer getrennt.",
   "Dissolve": "Blende",
   "Done": "Fertig",
   "Door": "Tür",
   "Drag it into a playlist or a library": "Zieh es in einen Ablauf oder eine Bibliothek",
   "Drag to give the media more rows, or fewer": "Ziehen, um den Medien mehr oder weniger Reihen zu geben",
   "Duplicate": "Duplizieren",
   "Edit": {
    "in": [
     [
      "#modes",
      "Editor"
     ]
    ],
    "else": "Bearbeiten"
   },
   "Edit this slide": "Diese Folie bearbeiten",
   "Edit Words": "Text bearbeiten",
   "End here": "Bis hier",
   "End the video where it is now, every time": "Das Video jedes Mal an der jetzigen Stelle enden lassen",
   "Ends at": "Endet",
   "English": "Englisch",
   "Every other transition": "Alle anderen Übergänge und wie lange sie dauern",
   "every song you keep": "alle deine Lieder",
   "Exporting is done at the computer for now.": "Exportiert wird vorerst am Computer.",
   "Fade": "Verblassen",
   "Fade Black": "Über Schwarz",
   "Fade White": "Über Weiß",
   "File": {
    "in": [
     [
      ".vd",
      "Datei"
     ]
    ],
    "else": "Datei"
   },
   "Fill with Song…": "Mit Lied füllen…",
   "Filter": "Filtern",
   "Find a song, a line or a verse": "Lied, Zeile oder Vers suchen",
   "Find a song, a line, or a verse": "Lied, Zeile oder Vers suchen",
   "Find a Song": "Lied suchen",
   "First slide of the song, or verse in Bible": "Erste Folie des Lieds, oder erster Vers in der Bibel",
   "Flip": "Umdrehen",
   "Fly In": "Einfliegen",
   "Folders become libraries": "Aus Ordnern werden Bibliotheken",
   "Forward 15 seconds": "15 Sekunden vor",
   "Free songbooks are added at the computer for now.": "Kostenlose Liederbücher werden vorerst am Computer hinzugefügt.",
   "Free Songbooks…": "Kostenlose Liederbücher…",
   "Go to Next": "Automatisch weiter",
   "Go to the next item": "Zum nächsten Eintrag gehen",
   "Go to the slide on screen": "Zur Folie gehen, die gerade live ist",
   "Goes On to the Next Song": "Geht zum nächsten Lied",
   "Going places": "Gehe zu",
   "Gone": {
    "in": [
     [
      ".vd",
      "Gespielt"
     ]
    ],
    "else": "Entfernt"
   },
   "Grid": "Raster",
   "Group": "Teil",
   "Hide": "Ausblenden",
   "Hide the media strip": "Medienleiste verbergen",
   "Hot Key…": "Tastenkürzel…",
   "How slides and media go on screen": "Wie Folien und Medien auf dem Bildschirm erscheinen",
   "How the slides are drawn here": "Wie die Folien hier aussehen",
   "Import Folder…": "Ordner importieren…",
   "Import Songs": "Lieder importieren",
   "Import…": "Importieren…",
   "Importing a folder of songs is done at the computer for now.": "Ein Ordner mit Liedern wird vorerst am Computer importiert.",
   "In Edit: a new text box, duplicate, pick everything": "Im Editor: neues Textfeld, duplizieren, alles auswählen",
   "In Edit: nudge the picked object (Shift for one pixel)": "Im Editor: ausgewähltes Objekt verschieben (mit Umschalt um ein Pixel)",
   "Install": "Installieren",
   "Install from File…": "Aus Datei installieren…",
   "Iris": "Iris",
   "is empty": "ist leer",
   "Jump": "Springen",
   "Jump to a group (C for the chorus), or a slide’s own hot key": "Zu einem Liedteil springen (C für den Refrain) oder zur eigenen Schnelltaste einer Folie",
   "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)": "Weiterspielen, bis gestoppt wird: nach dem letzten Track wieder mit dem ersten beginnen (ist „Nacheinander“ aus, diesen Track wiederholen)",
   "Keys": "Tasten",
   "Label": "Bezeichnung",
   "Languages": "Sprachen",
   "Large": "Groß",
   "Last slide of the song, or verse in Bible": "Letzte Folie des Lieds, oder letzter Vers in der Bibel",
   "Layout": "Layout",
   "Length": "Dauer",
   "Library": "Bibliothek",
   "List": "Liste",
   "Longest": "Längste",
   "Look a passage up, then Add to playlist": "Such eine Stelle, dann „Zum Ablauf hinzufügen“",
   "Looking up the Bible comes to the remote page with the next step. Use the Bible page at the computer for now.": "Das Nachschlagen in der Bibel kommt mit dem nächsten Schritt auf die Fernsteuerungsseite. Nutze vorerst die Bibel-Ansicht am Computer.",
   "Loop": {
    "in": [
     [
      ".lv-audio",
      "Schleife"
     ]
    ],
    "else": "Schleife"
   },
   "Loops": {
    "in": [
     [
      ".vd, .vd-handle",
      "Läuft in Schleife"
     ]
    ],
    "else": "Schleife"
   },
   "Lower third": "Bauchbinde",
   "Macros": "Makros",
   "Main": "Hauptdesign",
   "Media": "Medien",
   "Media goes on with": "Übergang für Medien",
   "Media Playlists": "Medienlisten",
   "Medium": "Mittel",
   "Menus and windows": "Menüs und Fenster",
   "Message": "Nachricht",
   "Messages": "Nachrichten",
   "More": "Mehr",
   "Move": "Auswahl bewegen",
   "Move Down": "Nach unten",
   "Move Earlier": "Früher",
   "Move In": "Hereinfahren",
   "Move Later": "Später",
   "Move Up": "Nach oben",
   "Mute": "Stummschalten",
   "New": {
    "in": [
     [
      ".sh-add",
      "Neu"
     ],
     [
      "[data-a=\"newPlaylist\"]",
      "Neu"
     ]
    ],
    "else": "Neuer Timer"
   },
   "New library": "Neue Bibliothek",
   "New Media Playlist…": "Neue Medienliste…",
   "New playlist": "Neuer Ablauf",
   "New Song or New Slides: from words, blank slides or files": "Neues Lied oder neue Folien: aus Text, leeren Folien oder Dateien",
   "New song": "Neues Lied",
   "Next": "Weiter",
   "Next at the end of a song goes on to the next song": "„Weiter“ am Ende eines Lieds geht zum nächsten Lied",
   "Next slide": "Nächste Folie",
   "Next track": "Nächster Track",
   "No macros yet": "Noch keine Makros",
   "No media is on screen": "Keine Medien auf den Bildschirmen",
   "No pictures or videos yet": "Noch keine Bilder oder Videos",
   "No props yet": "Noch keine Grafiken",
   "No song is open": "Kein Lied geöffnet",
   "No songs here yet. Make one, import some, or drag songs onto this library’s name.": "Hier sind noch keine Lieder. Erstelle eins, importiere welche oder ziehe Lieder auf den Namen dieser Bibliothek.",
   "No timers yet": "Noch keine Timer",
   "No tracks yet. Add music files from this computer.": "Noch keine Tracks. Füge Musikdateien von diesem Computer hinzu.",
   "Not connected to SoftPresenter. Trying again…": "Keine Verbindung zu SoftPresenter. Neuer Versuch …",
   "Notes": "Notizen",
   "Nothing": "Nichts",
   "Nothing found": "Nichts gefunden",
   "Nothing on screen": "Nichts live",
   "Nothing showing": "Nichts aktiv",
   "Nothing to play": "Nichts zum abspielen",
   "Nothing to redo": "Nichts zu wiederholen",
   "Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.": "Nichts zu melden. Hier erscheinen Probleme, Fragen und was außer Sicht geschieht (etwas zu einem anderen Ablauf hinzugefügt, eine Datei gelesen oder geschrieben).",
   "Nothing to undo": "Nichts zu widerrufen",
   "Notices": "Meldungen",
   "Notices: A question is waiting: click to answer it": "Meldungen: Eine Frage wartet. Klick, um zu antworten",
   "Notices: Something went wrong: click to see": "Meldungen: Etwas ist schiefgegangen. Klick, um es zu sehen",
   "Off": {
    "in": [
     [
      ".ui-sw",
      "Aus"
     ],
     [
      "#outAudience, #outStage",
      "Aus"
     ]
    ],
    "else": "Aus"
   },
   "ON": "EIN",
   "On screen": "Live",
   "ON SCREEN": "LIVE",
   "One language": "Eine Sprache",
   "Open": "Öffnen",
   "Open a group of choices; go back": "Untermenü öffnen; zurück",
   "Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive": "Timer, Nachrichten, Grafiken, Makros, Bühne, Audio, VoxLive öffnen",
   "Or use the sample backgrounds": "Oder Beispielhintergründe",
   "Order": "Ordnen",
   "Other languages": "Andere Sprachen",
   "Password": "Passwort",
   "Paste": "Einfügen",
   "Paste Style": "Stil einfügen",
   "Pause": "Pause",
   "Pick several in the left column: grow the pick, or pick them all": "Mehrere in der linken Spalte auswählen: die Auswahl erweitern oder alle auswählen",
   "Picture": "Bild",
   "Pictures": "Bilder",
   "Placeholder": "Platzhalter",
   "Play": "Abspielen",
   "Play on Announcements Layer": "Auf der Ankündigungsebene abspielen",
   "Play the tracks in a random order": "Die Tracks in zufälliger Reihenfolge abspielen",
   "Play this track": "Diesen Track abspielen",
   "Play through": "Nacheinander",
   "Playing": "Läuft",
   "Playlist": "Ablauf",
   "Playlists": "Abläufe",
   "Playlists and libraries": "Abläufe und Bibliotheken",
   "Press / to search from anywhere": "Drück /, um von überall zu suchen",
   "Prev": "Zurück",
   "Previous": "Zurück",
   "Previous slide": "Vorherige Folie",
   "Previous track": "Vorheriger Track",
   "Props": "Grafiken",
   "Public domain": "Gemeinfrei",
   "Publisher": "Verlag",
   "Push": "Schieben",
   "Put it on screen": "Auf dem Bildschirm zeigen",
   "Quick Help": "Schnellhilfe",
   "Quick Help: switch it on, then point at anything to see what it does. For every key, press ?": "Schnellhilfe: Schalte sie ein und zeige dann auf etwas, um zu sehen, was es tut. Für alle Tasten drücke ?",
   "Ready": "Bereit",
   "Reconnecting…": "Verbindung wird wiederhergestellt …",
   "Redo": "Wiederholen",
   "Remote": "Fernbedienung",
   "Remote Control": "Fernsteuerung",
   "Remove from Playlist": "Aus dem Ablauf entfernen",
   "Rename": "Umbenennen",
   "Reorder or Remove…": "Umordnen oder entfernen…",
   "Reset": "Zurücksetzen",
   "Reveal": "Aufdecken",
   "Running the slides": "Folien steuern",
   "s": "s",
   "Save": "Sichern",
   "Saved": "Gespeicherte",
   "Scaling": "Skalierung",
   "Screen": "Bildschirm",
   "Screens": "Bildschirme",
   "Service": "Ablauf",
   "Service (⌥S)": "Ablauf (⌥S)",
   "Service, Bible (ready for a reference), Edit (in the app ⌘1 ⌘2 ⌘3; a browser keeps those)": "Ablauf, Bibel (bereit für eine Bibelstelle), Editor (in der App ⌘1 ⌘2 ⌘3; ein Browser behält diese für sich)",
   "Settings": "Einstellungen",
   "Settings are changed at the computer.": "Einstellungen werden am Computer geändert.",
   "Shared by churches": "Von Gemeinden geteilt",
   "Show": "Zeigen",
   "Show Media": "Medien zeigen",
   "The Bible page at the computer has changed, so nothing was put on screen. Check the passage, then show it again.": "Die Bibelseite am Computer hat sich geändert, deshalb wurde nichts angezeigt. Prüfe die Stelle und zeige sie dann noch einmal.",
   "Show keys on buttons": "Tasten an Schaltflächen anzeigen",
   "Show that picture or video": "Dieses Bild oder Video zeigen",
   "Show the slides as": "Folien anzeigen als",
   "Shuffle": "Zufällig",
   "Sign In": "Anmelden",
   "Sign Out": "Abmelden",
   "Sign out of this device?": "Dieses Gerät abmelden?",
   "Sign Out of This Device…": "Von diesem Gerät abmelden …",
   "Signing in…": "Anmeldung läuft …",
   "Size": "Größe",
   "Slide": "Folie",
   "Slide size": "Foliengröße",
   "Slides": "Folien",
   "Slides go on with": "Übergang für Folien",
   "Slides…": "Folien…",
   "Small": "Klein",
   "SoftPresenter forgets this device. Signing in again needs the password.": "SoftPresenter vergisst dieses Gerät. Für die nächste Anmeldung brauchst du das Passwort.",
   "SoftPresenter Remote Control": "SoftPresenter Fernsteuerung",
   "Something went wrong: click to see": "Etwas ist schiefgegangen: Klicke, um es anzusehen",
   "Song": "Lied",
   "Song Files…": "Lieddateien…",
   "Sound": "Ton",
   "Split": "Teilen",
   "Stage": "Bühne",
   "Stage screens on or off (⇧⌘2)": "Bildschirme auf der Bühne ein- oder ausschalten (⇧⌘2)",
   "Start": "Starten",
   "Start again from the beginning": "Wieder von vorn beginnen",
   "Start here": "Ab hier",
   "Start or stop": "Starten oder anhalten",
   "Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track": "Diesen Timer starten, diese Nachricht oder Grafik zeigen, dieses Makro ausführen, die Bühne auf dieses Layout umschalten, diesen Track abspielen",
   "Start the video from where it is now, every time": "Das Video jedes Mal ab der jetzigen Stelle starten",
   "Starts at": "Beginnt",
   "Stay on the last picture": "Auf dem letzten Bild bleiben",
   "Stays on the Last Slide": "Bleibt auf der letzten Folie",
   "Stop": "Stopp",
   "Swap": "Tauschen",
   "Table": "Tabelle",
   "Take off": "Ausblenden",
   "Take the video off the screen": "Das Video vom Bildschirm nehmen",
   "Template": "Vorlage",
   "Test pattern:": "Testbild:",
   "The backdrop is set at the computer for now: Settings › Screens.": "Das Grundbild wird vorerst am Computer gewählt: Einstellungen › Bildschirme.",
   "The computer didn't answer.": "Der Computer hat nicht geantwortet.",
   "The item above or below, picked at its first slide; in Bible, the verse before or after": "Eintrag darüber oder darunter; in der Bibel den Vers davor oder danach auswählen",
   "The keys listed in Settings › Keys do what it says there. Any other key can be added.": "Die Tasten unter Einstellungen › Tasten tun, was dort steht. Jede andere Taste lässt sich hinzufügen.",
   "The live tools": "Live-Werkzeuge",
   "The menu for the slide on screen": "Das Menü der Folie, die gerade live ist",
   "The picked slide or verse goes on screen (after a search, or ↑ ↓)": "Die ausgewählte Folie oder der ausgewählte Vers geht auf die Bildschirme (nach einer Suche oder ↑ ↓)",
   "The sample backgrounds are added at the computer for now: the media bin’s list, Add the Sample Backgrounds.": "Die Beispielhintergründe werden vorerst am Computer hinzugefügt: in der Liste der Mediathek, „Beispielhintergründe hinzufügen“.",
   "The video's sound, on or off": "Der Ton des Videos, an oder aus",
   "The video's volume": "Die Lautstärke des Videos",
   "The volume videos play at is set at the computer for now.": "Die Lautstärke der Videos wird vorerst am Computer eingestellt.",
   "The whole video again": "Wieder das ganze Video",
   "Theme": "Design",
   "then 1–9": "dann 1 … 9",
   "Then clears": "Wird dann ausgeblendet",
   "This device is remembered once it signs in, until it is forgotten in Settings › Phone remote on the computer.": "Dieses Gerät wird nach der Anmeldung gemerkt, bis es am Computer unter Einstellungen › Fernbedienung vergessen wird.",
   "This Device…": "Dieses Gerät…",
   "This input’s sound, on or off": "Ton dieses Eingangs ein- oder ausschalten",
   "This library has no songs yet.": "Diese Bibliothek hat noch keine Lieder.",
   "This list": "Diese Liste (unten: „Tasten an Schaltflächen anzeigen“)",
   "This picture": "Dieses Bild",
   "Timers": "Timer",
   "track": "Track",
   "Transition": "Übergang",
   "Transitions": "Übergänge",
   "Translation": "Übersetzung",
   "Two languages": "Zwei Sprachen",
   "Type a message for the screens": "Tippe eine Nachricht für die Bildschirme",
   "Type the message first.": "Schreib zuerst die Nachricht.",
   "Typing in a box: bold, italic, underlined, for the words selected (or the whole box)": "Beim Tippen in einem Feld: fett, kursiv, unterstrichen, für den markierten Text (oder das ganze Feld)",
   "Undo": "Widerrufen",
   "Undo, redo": "Widerrufen, wiederholen",
   "Use as Backdrop": "Als Grundbild verwenden",
   "Use it in": "Verwenden in",
   "Verse 1": "Strophe 1",
   "Verse 2": "Strophe 2",
   "Video": "Video",
   "Video inputs are added at the computer for now.": "Videoeingänge werden vorerst am Computer hinzugefügt.",
   "View": "Ansicht",
   "Volume": "Lautstärke",
   "Waiting for SoftPresenter": "Warten auf SoftPresenter",
   "Waiting for SoftPresenter to answer. Try again in a moment.": "SoftPresenter hat noch nicht geantwortet. Versuch es gleich noch einmal.",
   "When a track ends, go on to the next": "Wenn ein Track endet, zum nächsten gehen",
   "Where in the track": "Stelle im Track",
   "Where the message goes": "Wohin die Nachricht geht",
   "White": "Weiß",
   "Wipe": "Wischen",
   "With nothing on screen, move the pick; Space or Page Down or Enter puts it on": "Ist nichts auf den Bildschirmen, bewegst du die Auswahl; Leertaste, Bild ab oder Enter zeigt sie",
   "Words": {
    "in": [
     [
      ".ui-sheet",
      "Text"
     ]
    ],
    "else": "Text"
   },
   "Words from Text…": "Liedtexte aus Textdateien…",
   "Words only": "Nur Text",
   "Words Only": "Nur Text",
   "Year": "Jahr",
   "Your languages": "Deine Sprachen",
   "Zoom In": "Hineinzoomen",
   "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.": "Ob ein Handy, iPad oder Mac seinen Bildschirm zeigen darf, entscheidest du am Computer, nicht über die Fernsteuerung.",
   "There is no track to play. Add music at the computer.": "Es gibt keinen Track zum Abspielen. Füge am Computer Musik hinzu.",
   "Not connected to SoftPresenter.": "Keine Verbindung zu SoftPresenter.",
   "Find a song, a line of its words, or a Bible verse. Press / to start typing.": "Finde ein Lied, eine Textzeile oder einen Bibelvers. Drück /, um zu tippen.",
   "Open this item. Its slides show in the middle; nothing changes on screen.": "Diesen Eintrag öffnen. Seine Folien erscheinen in der Mitte; auf den Bildschirmen ändert sich nichts.",
   "More to do with this.": "Weitere Aktionen dazu.",
   "Type to show only the items whose names have these letters.": "Tippe, um nur die Einträge anzuzeigen, deren Namen diese Buchstaben enthalten.",
   "Put this slide on screen.": "Diese Folie auf die Bildschirme bringen.",
   "Show this picture or video on the media layer, behind the words.": "Dieses Bild oder Video auf der Medienebene zeigen, hinter dem Text.",
   "Choose what goes in this empty place in the playlist.": "Wähle, was an diesen leeren Platz im Ablauf kommt.",
   "Change slides at once, with no fade.": "Folien wechseln sofort, ohne Blende.",
   "Fade from one slide to the next.": "Von einer Folie zur nächsten überblenden.",
   "How large the slides are drawn here.": "Wie groß die Folien hier gezeichnet werden.",
   "Which screens this preview shows: the audience’s or the stage’s.": "Welche Bildschirme diese Vorschau zeigt: die im Saal oder die auf der Bühne.",
   "Take everything off the screens.": "Alles von den Bildschirmen nehmen.",
   "Put this timer back to its full time.": "Diesen Timer auf seine volle Zeit zurücksetzen.",
   "Type words to show once, without keeping them as a message.": "Text eintippen, um ihn einmal zu zeigen, ohne ihn als Nachricht zu speichern.",
   "Show this message on the screens, or take it off.": "Diese Nachricht auf den Bildschirmen zeigen oder wieder wegnehmen.",
   "Choose which audio playlist plays.": "Wähle, welche Audioliste spielt.",
   "Move to another place in the track.": "Zu einer anderen Stelle im Track springen.",
   "How loud the music plays.": "Wie laut die Musik spielt.",
   "How long one track fades into the next": "Wie lange ein Track in den nächsten überblendet",
   "Add music to this audio playlist.": "Musik zu dieser Audioliste hinzufügen.",
   "Show or hide the playlist.": "Den Ablauf anzeigen oder verbergen.",
   "Go back to the slide before.": "Zurück zur vorherigen Folie.",
   "Go on to the next slide.": "Weiter zur nächsten Folie.",
   "At the End": "Am Ende",
   "Band": "Balken",
   "What the audience sees": "Was das Publikum sieht",
   "1 item": "1 Eintrag",
   "No slide on screen": "Keine Folie live",
   "words hidden": "Text ausgeblendet",
   "more of this slide": "mehr von dieser Folie",
   "The end of this item": "Ende dieses Eintrags",
   "The end of the service": "Ende des Ablaufs",
   "New Media Playlist": "Neue Medienliste",
   "This media playlist is empty. Add pictures or videos": "Diese Medienliste ist leer. Bilder oder Videos hinzufügen",
   "New notices": "Neue Meldungen",
   "Notices: New notices": "Meldungen: neue Meldungen",
   "This media playlist is empty": "Diese Medienliste ist leer",
   "Clicks here play on the Announcements layer": "Klicks hier gehen auf die Ankündigungsebene",
   "Clicks here play on Announcements; video inputs go behind the words": "Klicks gehen auf die Ankündigungen, Videoeingänge hinter den Text",
   "Plays on Announcements · over the slides": "Auf Ankündigungen · über den Folien",
   "1 step": "1 Schritt",
   "when SoftPresenter opens": "beim Öffnen von SoftPresenter",
   "Run": "Ausführen",
   "Stays until taken off": "Bis zum Entfernen",
   "Play This Playlist": "Diese Liste abspielen",
   "Muted": "Stumm",
   "Sound back on": "Ton wieder ein",
   "Run this macro now": "Dieses Makro jetzt ausführen",
   "On stage": "Auf der Bühne",
   "Switch the audience screens off?": "Bildschirme im Saal ausschalten?",
   "Switch the stage screens off?": "Bildschirme auf der Bühne ausschalten?",
   "The congregation sees nothing on them until they are switched on again.": "Die Gemeinde sieht darauf nichts, bis sie wieder eingeschaltet werden.",
   "The people on the stage see nothing on them until they are switched on again.": "Die Leute auf der Bühne sehen darauf nichts, bis sie wieder eingeschaltet werden.",
   "Switch Off": "Ausschalten",
   "Look Up": "Suchen",
   "Looked up": "Zuletzt gesucht",
   "Look it up": "Nachschlagen",
   "A book, chapter and verse": "Buch, Kapitel und Vers",
   "Type a book, a chapter and a verse in any of the app’s languages, such as John 3:16 or Johannes 3,16. The verses come in the translations chosen at the computer.": "Gib Buch, Kapitel und Vers in einer der Sprachen der App ein, etwa Johannes 3,16 oder John 3:16. Die Verse erscheinen in den am Computer gewählten Übersetzungen.",
   "Tap to show it": "Zum Zeigen tippen",
   "In the Service": "Im Ablauf",
   "Open it in Service": "Im Ablauf öffnen",
   "Next item": "Nächster Eintrag",
   "Looking…": "Suche …",
   "Open Again": "Wieder öffnen",
   "Back": "Zurück",
   "Next goes on through the chapter:": "„Weiter“ geht im Kapitel weiter:",
   "Next:": "Weiter:",
   "This is the end: Next changes nothing.": "Das ist das Ende: „Weiter“ ändert nichts.",
   "Previous Track": "Vorheriger Track",
   "Next Track": "Nächster Track",
   "Announcements": "Ankündigungen",
   "Type the Room’s Code": "Gib den Code des Raums ein",
   "Sign In with the Password": "Mit dem Passwort anmelden",
   "Try Again": "Erneut versuchen",
   "Another phone is running this room now": "Ein anderes Handy steuert diesen Raum gerade",
   "This phone was signed out when it joined. To run the room again, ask them to leave first: the room’s code comes back on its screen once nobody is running it.": "Als es beigetreten ist, wurde dieses Handy abgemeldet. Um den Raum wieder zu steuern, bitte die andere Person zuerst, ihn zu verlassen: Der Code des Raums erscheint wieder auf dem Bildschirm, sobald niemand ihn steuert.",
   "This phone was signed out of the room": "Dieses Handy wurde vom Raum abgemeldet",
   "The room’s admin let the room go. Its code is on the room’s screen again.": "Der Administrator hat den Raum freigegeben. Der Code steht wieder auf dem Bildschirm des Raums.",
   "The room was let go": "Der Raum wurde freigegeben",
   "This phone was away for more than 10 minutes, so another phone could join with the room’s code.": "Dieses Handy war mehr als 10 Minuten weg, also konnte ein anderes Handy mit dem Code des Raums beitreten.",
   "You left the room": "Du hast den Raum verlassen",
   "To come back, use the code on the room’s screen.": "Um zurückzukommen, nutze den Code auf dem Bildschirm des Raums.",
   "This phone isn’t running the room any more": "Dieses Handy steuert den Raum nicht mehr",
   "To run it again, use the code on the room’s screen.": "Um ihn wieder zu steuern, nutze den Code auf dem Bildschirm des Raums.",
   "The main desk has this room": "Der Hauptcomputer steuert diesen Raum",
   "You can watch. The keys come back when the desk lets go.": "Du kannst zusehen. Die Tasten kommen zurück, wenn der Hauptcomputer den Raum freigibt.",
   "Room": "Raum",
   "This device is running this room’s screens. Settings, and deleting what is kept on the box, need the password.": "Dieses Gerät steuert die Bildschirme dieses Raums. Für Einstellungen und zum Löschen von Gespeichertem auf dem Raumgerät braucht man das Passwort.",
   "Leave This Room": "Diesen Raum verlassen",
   "This device stops running the room, and the room’s code comes back on its screen": "Dieses Gerät steuert den Raum nicht mehr, und der Code des Raums erscheint wieder auf dem Bildschirm",
   "For the room’s admin: everything, with settings": "Für den Administrator des Raums: alles, mit den Einstellungen",
   "Something is on the screen": "Etwas ist auf dem Bildschirm",
   "Nobody can join this room while something is showing. If you leave now, the screen stays as it is until an admin clears it.": "Niemand kann diesem Raum beitreten, solange etwas zu sehen ist. Wenn du jetzt gehst, bleibt der Bildschirm, wie er ist, bis ein Administrator alles ausblendet.",
   "Clear All and Leave": "Alles ausblenden und verlassen",
   "This phone couldn’t leave the room. Try again.": "Dieses Handy konnte den Raum nicht verlassen. Versuch es noch einmal.",
   "SoftPresenter said no.": "SoftPresenter hat abgelehnt.",
   "Back to Settings": "Zurück zu Einstellungen",
   "Canva Sync": "Canva Sync",
   "The main computer keeps the screens. To run the room again, use the room’s code once it is back on the screen.": "Der Hauptcomputer behält die Bildschirme. Um den Raum wieder zu steuern, benutze den Code des Raums, sobald er wieder auf dem Bildschirm steht.",
   "The file sent to this computer is deleted too. This can’t be undone.": "Die an diesen Computer gesendete Datei wird mitgelöscht. Das lässt sich nicht rückgängig machen.",
   "The file stays where it is on the computer. This can’t be undone.": "Die Datei bleibt auf dem Computer, wo sie ist. Das lässt sich nicht rückgängig machen.",
   "A camera or computer sending over NDI shows here as soon as it is there.": "Eine Kamera oder ein Computer, der über NDI sendet, erscheint hier, sobald er da ist.",
   "NDI isn’t installed, so cameras and computers on the network don’t show here.": "NDI ist nicht installiert, daher erscheinen Kameras und Computer im Netzwerk hier nicht.",
   "Not sending": "Sendet nicht",
   "No signal": "Kein Signal",
   "NDI not installed": "NDI fehlt",
   "Looking for video inputs…": "Suche nach Videoeingängen …",
   "No video inputs yet": "Noch keine Videoeingänge",
   "Still looking on the network…": "Suche im Netzwerk läuft noch …",
   "New inputs show here by themselves": "Neue Eingänge erscheinen hier von selbst",
   "Install NDI…": "NDI installieren…",
   "Already in the strip": "Schon in der Leiste",
   "What the screens say. {Clock} is the time; {Timer: Name} is a timer.": "Was die Bildschirme zeigen. {Clock} ist die Uhrzeit; {Timer: Name} ist ein Timer.",
   "There is no such timer": "Diesen Timer gibt es nicht",
   "It has a picture now": "Hat gerade ein Bild",
   "Video input": "Videoeingang",
   "Waiting for a picture": "Wartet auf ein Bild",
   "No picture": "Kein Bild",
   "Waiting": "Wartet",
   "No picture now": "Hat gerade kein Bild",
   "iPhone, iPad or Mac screen": "Bildschirm von iPhone, iPad oder Mac",
   "AirPlay is off": "AirPlay ist aus",
   "An AirPlay box is on the screens now, so its picture will show at once, with its sound if the box has Sound on.": "Gerade ist ein AirPlay-Feld auf den Bildschirmen, das Bild erscheint also sofort, mit Ton, wenn er im Feld eingeschaltet ist.",
   "Waiting for a device": "Wartet auf ein Gerät",
   "AirPlay is switched off": "AirPlay ist ausgeschaltet",
   "The main computer is in control of this room.": "Der Hauptcomputer steuert diesen Raum.",
   "AT THE END": "AM ENDE",
   "STARTS AT": "BEGINNT BEI",
   "ENDS AT": "ENDET BEI",
   "STOP": "STOPP",
   "LOOP": "SCHLEIFE",
   "NEXT": "WEITER",
   "Drag it into a playlist": "Zieh es in einen Ablauf",
   "Import songs or slides": "Lieder oder Folien importieren",
   "Show a message": "Eine Nachricht zeigen",
   "Song libraries": "Liedbibliotheken",
   "The car with the lights on, please": "Das Auto mit eingeschaltetem Licht, bitte",
   "This sample only has": "Dieses Beispiel hat nur",
   "Unmute": "Ton einschalten",
   "VoxLive": "VoxLive",
   "Words once…": "Schnellnachricht…",
   "Books": "Bücher",
   "History": "Verlauf",
   "Page": "Seite",
   "Book": "Buch",
   "Old Testament": "Altes Testament",
   "New Testament": "Neues Testament",
   "Ch": "Kap.",
   "chapter": "Kapitel",
   "· ⇧ for a passage": "· ⇧ für mehrere Verse",
   "Passages that were on screen are listed here, newest first.": "Hier stehen die Bibelstellen, die gezeigt wurden, die neuesten zuerst.",
   "John 3:16 · Пс 22 · or words": "Joh 3,16 · Пс 22 · oder Wörter",
   "Lists": "Listen",
   "Right-click for another playlist": "Rechtsklick für einen anderen Ablauf",
   "Look up a passage and press Show to put it on screen.": "Schlage eine Bibelstelle nach und drücke „Zeigen“, um sie auf den Bildschirm zu bringen.",
   "Tap a verse to show it.": "Tippe auf einen Vers, um ihn zu zeigen.",
   "Tap a verse, then tap it again to show it.": "Tippe auf einen Vers und dann noch einmal darauf, um ihn zu zeigen.",
   "Look up a passage, then click a verse to put it on screen.": "Schlage eine Bibelstelle nach und klicke dann auf einen Vers, um ihn auf den Bildschirm zu bringen.",
   "Look up a passage, then click a verse twice to put it on screen.": "Schlage eine Bibelstelle nach und klicke dann zweimal auf einen Vers, um ihn auf den Bildschirm zu bringen.",
   "Click a verse to put it on screen. Space and the arrows go on through the chapter.": "Klicke auf einen Vers, um ihn auf die Bildschirme zu bringen. Mit der Leertaste und den Pfeiltasten geht es weiter durchs Kapitel.",
   "Click a verse to pick it; click it again to put it on screen. Space and the arrows go on through the chapter.": "Klicke auf einen Vers, um ihn auszuwählen; ein weiterer Klick darauf bringt ihn auf die Bildschirme. Mit der Leertaste und den Pfeiltasten geht es weiter durchs Kapitel.",
   "A double-click puts a slide on screen. Within the item already on screen, one click does; on the Bible page it always takes two.": "Ein Doppelklick bringt eine Folie auf die Bildschirme. Im Eintrag, der schon live ist, genügt ein Klick; auf der Bibelseite sind es immer zwei.",
   "As in SoftProjector. Within the item already on screen, one click still shows; on the Bible page it always takes two.": "Wie in SoftProjector. Im Eintrag, der schon live ist, genügt weiterhin ein Klick; auf der Bibelseite sind es immer zwei.",
   "Enter puts up the verse with the ring; Space does too while nothing is on screen.": "Enter zeigt den umrahmten Vers; die Leertaste auch, solange nichts auf den Bildschirmen ist.",
   "Puts this verse on the screens. Where slides go up with a double-click, the first click rings it and the next puts it up.": "Bringt diesen Vers auf die Bildschirme. Wo Folien mit einem Doppelklick gezeigt werden, umrahmt ihn der erste Klick und der nächste zeigt ihn.",
   "SoftPresenter is older than this page. Load the page again.": "SoftPresenter ist älter als diese Seite. Lade die Seite neu.",
   "This passage reads differently now, so it wasn’t added. Check it, then add it again.": "Diese Bibelstelle lautet jetzt anders und wurde deshalb nicht hinzugefügt. Prüfe sie und füge sie dann noch einmal hinzu.",
   "Verse": {
    "in": [
     [
      ".br-verses",
      "Vers"
     ],
     [
      ".bkl-nums",
      "Vers"
     ]
    ],
    "else": "Verse"
   },
   "New Playlist…": "Neuer Ablauf…",
   "Add to New Playlist…": "Zu neuem Ablauf hinzufügen…",
   "Name": "Name",
   "Remove": "Entfernen",
   "Delete Playlist": "Ablauf löschen",
   "Create": "Erstellen",
   "New Song": "Neues Lied",
   "New Slides": "Neue Folien",
   "Start with": "Beginnen mit",
   "Blank slides": "Leere Folien",
   "Main Theme": "Hauptdesign",
   "Loop to First Slide": "Schleife: zurück zur ersten Folie",
   "CCLI song number": "CCLI-Liednummer",
   "Usual": "Üblich",
   "New audio playlist": "Neue Audioliste",
   "In this playlist": "In diesem Ablauf",
   "Start from words you type or paste.": "Mit Text beginnen, den du tippst oder einfügst.",
   "Start with one empty slide.": "Mit einer leeren Folie beginnen.",
   "The song’s words, if you have them: a blank line starts a new slide.": "Der Liedtext, falls du ihn hast: Eine Leerzeile beginnt eine neue Folie.",
   "A line in square brackets starts a group; a blank line starts a new slide; -- before a line starts its translation.": "Eine Zeile in eckigen Klammern beginnt einen Teil; eine Leerzeile beginnt eine neue Folie; -- vor einer Zeile beginnt ihre Übersetzung.",
   "It starts with one slide. Add more, and what goes on them, in the Edit view.": "Sie beginnt mit einer Folie. Weitere Folien und ihren Inhalt fügst du in der Ansicht „Bearbeiten“ hinzu.",
   "Who wrote the song, for its copyright line.": "Wer das Lied geschrieben hat, für die Copyright-Zeile.",
   "The song’s number in the CCLI catalogue, for its copyright line.": "Die Nummer des Lieds im CCLI-Katalog, für die Copyright-Zeile.",
   "New header": "Neue Überschrift",
   "New placeholder": "Neuer Platzhalter",
   "What it keeps a place for": "Wofür der Platz frei bleibt",
   "OK": "OK",
   "Rename playlist": "Ablauf umbenennen",
   "The songs theme": "Das Design der Lieder",
   "Choose a song": "Lied auswählen",
   "No songs match": "Keine passenden Lieder",
   "Its songs stay in the library.": "Seine Lieder bleiben in der Bibliothek.",
   "Move up": "Nach oben",
   "Move down": "Nach unten",
   "Nothing in this service yet.": "In diesem Gottesdienst ist noch nichts.",
   "An empty slide to lay out yourself": "Eine leere Folie, die du selbst gestaltest",
   "Type or paste the words. They are split into slides and parts": "Tippe den Text oder füge ihn ein. Er wird in Folien und Teile aufgeteilt",
   "Its name in the library.": "Der Name in der Bibliothek.",
   "The theme its slides are drawn with.": "Das Design, mit dem die Folien gezeigt werden.",
   "Make it and open its slides.": "Erstellen und die Folien öffnen.",
   "Worship": {
    "in": [
     [
      "#askVal",
      "Lobpreis"
     ]
    ],
    "else": "Worship"
   },
   "Sermon slides": {
    "in": [
     [
      "#askVal",
      "Predigtfolien"
     ]
    ],
    "else": "Sermon slides"
   },
   "Sunday Morning": {
    "in": [
     [
      "#askVal",
      "Sonntagmorgen"
     ]
    ],
    "else": "Sunday Morning"
   },
   "Sunday Evening": {
    "in": [
     [
      "#askVal",
      "Sonntagabend"
     ]
    ],
    "else": "Sunday Evening"
   },
   "Changing songs, libraries and settings is done at the computer for now. Running the show and arranging playlists work from here.": "Lieder, Bibliotheken und Einstellungen werden vorerst am Computer geändert. Den Gottesdienst fahren und Abläufe zusammenstellen kannst du von hier aus.",
   "It is open now, so another playlist opens in its place.": "Er ist gerade geöffnet; an seiner Stelle öffnet sich ein anderer Ablauf.",
   "That changed since this page last showed it. Look again, then try.": "Das hat sich geändert, seit diese Seite es zuletzt gezeigt hat. Sieh noch einmal nach und versuche es erneut.",
   "Undo at the computer puts this back.": "„Rückgängig“ am Computer holt es zurück.",
   "The usual look": "Das übliche Aussehen",
   "Up": {
    "in": [
     [
      ".ph-ed-row",
      "Hoch"
     ]
    ],
    "else": "Up"
   },
   "Down": {
    "in": [
     [
      ".ph-ed-row",
      "Runter"
     ]
    ],
    "else": "Down"
   },
   "Keep It Until Switched Back": "Beibehalten, bis zurückgeschaltet wird",
   "Show the screens in": "Bildschirme zeigen in",
   "Pick a song on the left to see its slides.": "Wähle links ein Lied, um seine Folien zu sehen.",
   "Place in the video": "Stelle im Video",
   "None": "Nichts",
   "Change": "Wechseln",
   "Turn Off": "Ausschalten",
   "Turn On": "Einschalten",
   "On": "Ein",
   "After this song": "Nach diesem Lied",
   "After this": "Danach",
   "Start Over": "Von vorn",
   "Paused": "Pausiert",
   "Find a song": "Lied suchen",
   "on screen": "live",
   "All messages": "Alle Nachrichten",
   "All timers": "Alle Timer",
   "Sound On": "Ton an",
   "Sound Off": "Ton aus",
   "Add": "Hinzufügen",
   "Show All": "Alles zeigen",
   "Show the slide as after its last step": "Die Folie wie nach dem letzten Schritt zeigen"
  },
  "patterns": [
   {
    "re": "^Waiting for a picture from (.+)$",
    "to": "Wartet auf ein Bild von {1}",
    "key": "page.input_waiting"
   },
   {
    "re": "^(\\d*(?:[05-9]|1[1-4])) steps$",
    "to": "{1} Schritte",
    "key": "slides.tag.steps"
   },
   {
    "re": "^((?:\\d*[02-9])?[2-4]) steps$",
    "to": "{1} Schritte",
    "key": "slides.tag.steps"
   },
   {
    "re": "^((?:\\d*[02-9])?1) steps$",
    "to": "{1} Schritte",
    "key": "slides.tag.steps"
   },
   {
    "re": "^No picture from (.+)$",
    "to": "Kein Bild von {1}",
    "key": "page.input_none"
   },
   {
    "re": "^macOS kept SoftPresenter from reading these saved sign-ins: (.+?)\\. Nothing is lost\\. Press Try Again, and when macOS asks, choose Always Allow and type this Mac’s password\\. It asks once for each\\.$",
    "to": "macOS hat SoftPresenter diese gespeicherten Anmeldungen nicht lesen lassen: {1}. Es ist nichts verloren. Auf „Erneut versuchen“ drücken und, wenn macOS fragt, „Immer erlauben“ wählen und das Passwort dieses Mac eingeben. Es fragt für jede einmal.",
    "key": "notices.keychain.denied_many"
   },
   {
    "re": "^macOS kept SoftPresenter from reading the saved sign-in for (.+?)\\. Nothing is lost\\. Press Try Again, and when macOS asks, choose Always Allow and type this Mac’s password\\.$",
    "to": "macOS hat SoftPresenter die gespeicherte Anmeldung für {1} nicht lesen lassen. Es ist nichts verloren. Auf „Erneut versuchen“ drücken und, wenn macOS fragt, „Immer erlauben“ wählen und das Passwort dieses Mac eingeben.",
    "key": "notices.keychain.denied_one"
   },
   {
    "re": "^Nothing was found for “(.+)”\\. Type a book, a chapter and a verse\\.$",
    "to": "Zu „{1}“ wurde nichts gefunden. Gib Buch, Kapitel und Vers ein.",
    "key": "page.bible.nothing"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then the next item$",
    "to": "{1} lang · danach das nächste Element",
    "key": "page.media.long_next"
   },
   {
    "re": "^(.+) \\(⌥(\\d), then 1 to 9 for what is in it\\)$",
    "to": "{1t} (⌥{2}, dann 1 bis 9 für das, was darin ist)",
    "key": "page.tool_tab.hint"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then clears$",
    "to": "{1} lang · wird danach ausgeblendet",
    "key": "page.media.long_clears"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then stops$",
    "to": "{1} lang · stoppt danach",
    "key": "page.media.long_stops"
   },
   {
    "re": "^(\\d+) items · click to play them round$",
    "to": "Einträge: {1} · zum Abspielen klicken",
    "key": "page.slides.click_to_play"
   },
   {
    "re": "^(\\d+) items · tap to play them round$",
    "to": "Einträge: {1} · zum Abspielen tippen",
    "key": "page.slides.tap_to_play"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · loops$",
    "to": "{1} lang · Schleife",
    "key": "page.media.long_loops"
   },
   {
    "re": "^Delete (.+?) from the media bin\\?$",
    "to": "{1} aus der Mediathek löschen?",
    "key": "dialogs.delete_media"
   },
   {
    "re": "^Running SoftPresenter as (.+)$",
    "to": "SoftPresenter wird gesteuert als {1}",
    "key": "page.conn.as"
   },
   {
    "re": "^leaves after (\\d+(?:\\.\\d+)?)s$",
    "to": "verschwindet nach {1} s",
    "key": "page.message.leaves_after"
   },
   {
    "re": "^Clears itself after (\\d+)s$",
    "to": "Verschwindet nach {1} s",
    "key": "page.prop.clears_after"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long$",
    "to": "{1} lang",
    "key": "page.media.long"
   },
   {
    "re": "^Add to “(.+)” as a Slide$",
    "to": "Zu „{1}“ als Folie hinzufügen",
    "key": "page.media.add_as_slide"
   },
   {
    "re": "^Notices: (\\d+) need you$",
    "to": "Meldungen: {1} brauchen dich",
    "key": "page.notices.many"
   },
   {
    "re": "^(.+), (\\d+(?:\\.\\d+)?) s$",
    "to": "{1t}, {2} s",
    "key": "page.transition.comma_time"
   },
   {
    "re": "^Counts down from (.+?)$",
    "to": "Countdown ab {1}",
    "key": "tools.timer.down_from"
   },
   {
    "re": "^Add to Playlist “(.+)”$",
    "to": "Zum Ablauf „{1}“ hinzufügen",
    "key": "page.media.add_to_playlist"
   },
   {
    "re": "^(.+) (\\d+(?:\\.\\d+)?)s$",
    "to": "{1t} {2} s",
    "key": "page.transition.time"
   },
   {
    "re": "^Notices: 1 needs you$",
    "to": "Meldungen: 1 braucht dich",
    "key": "page.notices.one"
   },
   {
    "re": "^CCLI Licence # (.+)$",
    "to": "CCLI-Lizenz Nr. {1}",
    "key": "page.song.ccli"
   },
   {
    "re": "^Step (.+?) of (.+?)$",
    "to": "Schritt {1}/{2}",
    "key": "right.preview.build"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?) s$",
    "to": "{1} s",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?)s$",
    "to": "{1} s",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(.+?) libraries$",
    "to": "{1} Bibliotheken",
    "key": "setup.ready.libraries"
   },
   {
    "re": "^(.+) · details$",
    "to": "{1} · Details",
    "key": "page.song.details"
   },
   {
    "re": "^(\\d+) of (\\d+)$",
    "to": "{1} von {2}",
    "key": "slides.tag.step_of"
   },
   {
    "re": "^Bible · (.+)$",
    "to": "Bibel · {1}",
    "key": "page.find.bible_tag"
   },
   {
    "re": "^Add to (.+?)$",
    "to": "Zum Ablauf {1} hinzufügen",
    "key": "left.song.add_to"
   },
   {
    "re": "^(.+?) tracks$",
    "to": "{1} Tracks",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^(.+?) slides$",
    "to": "{1} Folien",
    "key": "edit.slides.dragged"
   },
   {
    "re": "^Song · (.+)$",
    "to": "Lied · {1}",
    "key": "find.tag.song_group"
   },
   {
    "re": "^(.+?) items$",
    "to": "{1} Einträge",
    "key": "media.items"
   },
   {
    "re": "^(.+?) songs$",
    "to": "{1} Lieder",
    "key": "integrations.songbooks.songs"
   },
   {
    "re": "^(.+?) track$",
    "to": "{1} Track",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Start (.+?)$",
    "to": "Starten: {1}",
    "key": "tools.steps.timer_start"
   },
   {
    "re": "^(\\d+) steps$",
    "to": "{1} Schritte",
    "key": "page.macro.steps"
   },
   {
    "re": "^(.+?) verse$",
    "to": "{1} Vers",
    "key": "biblepage.found.verses"
   },
   {
    "re": "^(\\d+) verses$",
    "to": "{1} Verse",
    "key": "biblepage.found.verses"
   },
   {
    "re": "^(.+?) video$",
    "to": "{1} Video",
    "key": "notices.pack.videos_plain"
   },
   {
    "re": "^Delete “(.+)”\\?$",
    "to": "„{1}“ löschen?",
    "key": "page.playlist.delete_ask"
   },
   {
    "re": "^Remove (\\d+) Items from Playlist$",
    "to": "{1} Einträge aus dem Ablauf entfernen",
    "key": "left.item.remove_many"
   },
   {
    "re": "^Move (\\d+) Up$",
    "to": "{1} Einträge nach oben",
    "key": "left.item.move_up_many"
   },
   {
    "re": "^Move (\\d+) Down$",
    "to": "{1} Einträge nach unten",
    "key": "left.item.move_down_many"
   },
   {
    "re": "^Another playlist has the same name\\. This one is number (\\d+) in the list; items in it: (\\d+)\\.$",
    "to": "Ein anderer Ablauf heißt genauso. Dieser ist Nummer {1} in der Liste; Einträge darin: {2}.",
    "key": "page.playlist.which_of_two"
   },
   {
    "re": "^1 step$",
    "to": "1 Schritt",
    "key": "slides.tag.steps"
   }
  ],
  "keys": {
   "Shift": "Umschalt"
  },
  "format": {
   "decimal": ",",
   "group": ".",
   "group_from": 4,
   "quote_open": "„",
   "quote_close": "“"
  }
 },
 "es": {
  "exact": {
   "+1 s": "+1 s",
   "+10 s": "+10 s",
   "−1 s": "−1 s",
   "−10 s": "−10 s",
   "1 song": "1 canción",
   "A Bible passage…": "Un pasaje de la Biblia…",
   "A header…": "Un encabezado…",
   "A Library Folder…": "Una carpeta de biblioteca…",
   "A media playlist": "Una lista multimedia",
   "A note for the people on stage": "Una nota para los que están en el escenario",
   "A picture": "Una imagen",
   "A picture or video": "Una imagen o un vídeo",
   "A placeholder…": "Un hueco…",
   "A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.": "Una lista es el orden de un culto: canciones, pasajes de la Biblia, imágenes y vídeos, en el orden en que van.",
   "A question is waiting: click to answer it": "Hay una pregunta esperando: haz clic para responderla",
   "a service, in order": "un culto, en orden",
   "A small tag beside each button with its key. Also in Settings › Keys.": "Una etiqueta pequeña junto a cada botón con su tecla. También en Ajustes › Teclas.",
   "A Song Bundle…": "Un paquete de canciones…",
   "A song…": "Una canción…",
   "A Table": "Tabla",
   "A video": "Un vídeo",
   "A video that plays again from its start": "Un vídeo que vuelve a empezar al terminar",
   "A–Z": "A–Z",
   "Actions": "Acciones",
   "Add a Bible passage": "Añadir un pasaje de la Biblia",
   "Add a header": "Añadir un encabezado",
   "Add a live video input: a camera or computer sending over NDI, or an iPhone, iPad or Mac screen": "Añade una entrada de vídeo en directo: una cámara o un ordenador que envía por NDI, o la pantalla de un iPhone, iPad o Mac",
   "Add a song": "Añadir una canción",
   "Add a track to this playlist": "Añade una pista a esta lista",
   "Add a video input": "Añadir una entrada de vídeo",
   "Add Media": "+ Multimedia",
   "Add pictures or videos": "Añadir imágenes o vídeos",
   "Add pictures or videos from this computer": "Añade imágenes o vídeos de este ordenador",
   "Add pictures or videos to show behind the words": "Añade imágenes o vídeos para mostrarlos detrás de la letra",
   "Add Slide": "Añadir diapositiva",
   "Add songs": "Añadir canciones",
   "Add the Sample Backgrounds": "Añadir los fondos de ejemplo",
   "Add to playlist": "Añadir a la lista",
   "Add to Playlist": "Añadir a una lista",
   "Add tracks": "Añadir pistas",
   "Add Video Input": "Añadir entrada",
   "Adding music is done at the computer for now.": "Por ahora, la música se añade en el ordenador.",
   "Adding pictures and videos from here comes with the next step. Add them at the computer for now.": "Añadir imágenes y vídeos desde aquí llegará en el próximo paso. Por ahora, añádelos en el ordenador.",
   "Advanced": {
    "in": [
     [
      ".st-navg",
      "Avanzado"
     ]
    ],
    "else": "Más"
   },
   "All Media": "Todo",
   "All slides": "Todas las diapositivas",
   "All verses": "Todos los versículos",
   "All Songs": "Todas las canciones",
   "Also on screen:": "También en pantalla:",
   "An empty place": "Un hueco",
   "Announce": "Anuncios",
   "Another…": "Otra…",
   "Arrangement": "Arreglo: reproducir los grupos de la canción en otro orden",
   "Artist": "Artista",
   "As listed": "Como está",
   "At the end": "Al final",
   "At the end of a song, Next": "Al final de una canción, “Siguiente”",
   "Audience": "Público",
   "Audience screens on or off (⇧⌘1)": "Pantallas del público: encender o apagar (⇧⌘1)",
   "Audience screens, stage screens, on or off": "Pantallas del público y del escenario, encender o apagar",
   "Audio": "Audio",
   "Audio playlist": "lista de audio",
   "Author": "Autor",
   "Back 15 seconds": "Retroceder 15 segundos",
   "Back to Screen": "Volver a Pantalla",
   "Back to Service": "Volver al culto",
   "Back to where the video starts": "Volver a donde empieza el vídeo",
   "Bible": "Biblia",
   "Bible, too (Bold while editing a slide)": "También Biblia (Negrita al editar una diapositiva)",
   "Bibles": "Biblias",
   "Blinds": "Persianas",
   "Built in": "Incluida",
   "Built-in": "Incluido",
   "Cancel": "Cancelar",
   "CCLI Song #": "N.º CCLI de la canción",
   "Change it": "Cambiarlo",
   "Changing things": "Cambios",
   "Checkerboard": "Tablero",
   "Choose": "Elegir",
   "Choose a library or playlist (⌘P)": "Elegir una lista o una biblioteca (⌘P)",
   "Choose a song…": "Elegir una canción…",
   "Choose which media the strip shows": "Elige qué multimedia muestra la tira",
   "Choosing from the menu bar is done at the computer, not from the remote page.": "Elegir en la barra de menús se hace en el ordenador, no desde la página remota.",
   "Choosing the stage layouts": "Elegir los diseños del escenario",
   "Chorus": "Coro",
   "Clear": {
    "in": [
     [
      ".vd",
      "Quitar"
     ]
    ],
    "else": "Quitar"
   },
   "CLEAR": {
    "in": [
     [
      ".video-points",
      "QUITAR"
     ]
    ],
    "else": "DESPEJADA"
   },
   "Clear All": "Borrar todo",
   "Clear everything": "Borrar todo",
   "Clear from the screen": "Quitar de la pantalla",
   "Clear it": "Quitarlo",
   "Clear the slide, media, props, audio or messages: the layer keys under the preview": "Quitar la diapositiva, lo multimedia, los gráficos, el audio o los mensajes: las teclas de capa bajo la vista previa",
   "Clearing": "Borrar",
   "Click to show it": "Haz clic para mostrarlo",
   "Clock": "Reloj",
   "Close": "Cerrar",
   "Colour bars": "Barras de color",
   "comes to the remote page with the next step. Use the computer for now.": "llegará a esta página en el próximo paso. Por ahora, usa el ordenador.",
   "Connect": "Conectar",
   "Connect Again": "Volver a conectar",
   "Connected": "Conectado",
   "Connecting…": "Conectando…",
   "Continuous": "Continuo",
   "Controls": "Controles",
   "Copy": "Copiar",
   "Copy Style": "Copiar estilo",
   "Copy, cut, paste the picked slides (objects in Edit)": "Copiar, cortar y pegar las diapositivas elegidas (objetos en Editar)",
   "Could not sign in.": "No se pudo iniciar sesión.",
   "Crossfade": "Fundido",
   "Cut": {
    "in": [
     [
      "#foot",
      "Corte"
     ]
    ],
    "else": "Cortar"
   },
   "Delete": {
    "in": [
     [
      ".ui-keys",
      "Supr"
     ]
    ],
    "else": "Eliminar"
   },
   "Delete Song from Library…": "Eliminar canción de la biblioteca…",
   "Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist’s items); songs in a library, pictures in the bin and screens ask first": "Eliminar lo elegido: lo que Deshacer recupera se elimina al momento (elementos de la lista, diapositivas, elementos de una lista multimedia); las canciones de una biblioteca, las imágenes de la mediateca y las pantallas preguntan antes",
   "Delete…": "Eliminar…",
   "Details": "Detalles: el autor, el editor y el número CCLI de la canción",
   "Disable": "Desactivar diapositiva",
   "Disconnected at the computer: click to connect again": "Desconectado desde el ordenador: haz clic para volver a conectar",
   "Disconnected at the computer.": "Desconectado desde el ordenador.",
   "Dissolve": "Fundido",
   "Done": "Hecho",
   "Door": "Puerta",
   "Drag it into a playlist or a library": "Arrástralo a una lista o a una biblioteca",
   "Drag to give the media more rows, or fewer": "Arrastra para dar más filas a los medios, o menos",
   "Duplicate": "Duplicar",
   "Edit": {
    "in": [
     [
      "#modes",
      "Editar"
     ]
    ],
    "else": "Editar"
   },
   "Edit this slide": "Editar esta diapositiva",
   "Edit Words": "Editar letra",
   "End here": "Hasta aquí",
   "End the video where it is now, every time": "Terminar el vídeo donde está ahora, siempre",
   "Ends at": "Termina",
   "English": "inglés",
   "Every other transition": "Todas las demás transiciones, y lo que tardan",
   "every song you keep": "todas tus canciones",
   "Exporting is done at the computer for now.": "Por ahora, se exporta en el ordenador.",
   "Fade": "Desvanecer",
   "Fade Black": "Desvanecer a negro",
   "Fade White": "Desvanecer a blanco",
   "File": {
    "in": [
     [
      ".vd",
      "Archivo"
     ]
    ],
    "else": "Archivo"
   },
   "Fill with Song…": "Rellenar con una canción…",
   "Filter": "Filtrar",
   "Find a song, a line or a verse": "Buscar una canción, una línea o un versículo",
   "Find a song, a line, or a verse": "Buscar canción, línea o versículo",
   "Find a Song": "Buscar una canción",
   "First slide of the song, or verse in Bible": "Primera diapositiva de la canción, o primer versículo en Biblia",
   "Flip": "Girar",
   "Fly In": "Entrar volando",
   "Folders become libraries": "Las carpetas se convierten en bibliotecas",
   "Forward 15 seconds": "Adelantar 15 segundos",
   "Free songbooks are added at the computer for now.": "Por ahora, los cancioneros gratis se añaden en el ordenador.",
   "Free Songbooks…": "Cancioneros gratis…",
   "Go to Next": "Pasar a la siguiente",
   "Go to the next item": "Pasar al siguiente elemento",
   "Go to the slide on screen": "Ir a la diapositiva que está en pantalla",
   "Goes On to the Next Song": "Pasa a la siguiente canción",
   "Going places": "Ir a sitios",
   "Gone": {
    "in": [
     [
      ".vd",
      "Tiempo"
     ]
    ],
    "else": "Ya no existe"
   },
   "Grid": "Cuadrícula",
   "Group": "Grupo",
   "Hide": "Ocultar",
   "Hide the media strip": "Ocultar la tira multimedia",
   "Hot Key…": "Tecla rápida…",
   "How slides and media go on screen": "Cómo aparecen en pantalla las diapositivas y el contenido multimedia",
   "How the slides are drawn here": "Cómo se muestran aquí las diapositivas",
   "Import Folder…": "Importar carpeta…",
   "Import Songs": "Importar canciones",
   "Import…": "Importar…",
   "Importing a folder of songs is done at the computer for now.": "Por ahora, una carpeta de canciones se importa en el ordenador.",
   "In Edit: a new text box, duplicate, pick everything": "En Editar: un cuadro de texto nuevo, duplicar, elegirlo todo",
   "In Edit: nudge the picked object (Shift for one pixel)": "En Editar: mover el objeto elegido (con Mayús, un píxel)",
   "Install": "Instalar",
   "Install from File…": "Instalar desde archivo…",
   "Iris": "Iris",
   "is empty": "está vacía",
   "Jump": "Saltar",
   "Jump to a group (C for the chorus), or a slide’s own hot key": "Saltar a un grupo (C para el coro), o a la tecla propia de una diapositiva",
   "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)": "Seguir sonando hasta que lo pares: tras la última pista, volver a empezar por la primera (con Continuo apagado, repetir esta pista)",
   "Keys": "Teclas",
   "Label": "Etiqueta",
   "Languages": "Idiomas",
   "Large": "Grande",
   "Last slide of the song, or verse in Bible": "Última diapositiva de la canción, o último versículo en Biblia",
   "Layout": "Diseño",
   "Length": "Duración",
   "Library": "Biblioteca",
   "List": "Lista",
   "Longest": "Más largas",
   "Look a passage up, then Add to playlist": "Busca un pasaje y luego pulsa Añadir a la lista",
   "Looking up the Bible comes to the remote page with the next step. Use the Bible page at the computer for now.": "Buscar en la Biblia llegará a esta página en el próximo paso. Por ahora, usa la página de la Biblia en el ordenador.",
   "Loop": {
    "in": [
     [
      ".lv-audio",
      "Repetir"
     ]
    ],
    "else": "En bucle"
   },
   "Loops": {
    "in": [
     [
      ".vd, .vd-handle",
      "En bucle"
     ]
    ],
    "else": "En bucle"
   },
   "Lower third": "Tercio inferior",
   "Macros": "Macros",
   "Main": "Principal",
   "Media": "Multimedia",
   "Media goes on with": "Transición multimedia",
   "Media Playlists": "Listas multimedia",
   "Medium": "Mediano",
   "Menus and windows": "Menús y ventanas",
   "Message": "Mensaje",
   "Messages": "Mensajes",
   "More": "Más",
   "Move": "Moverse",
   "Move Down": "Bajar",
   "Move Earlier": "Mover antes",
   "Move In": "Entrar",
   "Move Later": "Mover después",
   "Move Up": "Subir",
   "Mute": "Silenciar",
   "New": {
    "in": [
     [
      ".sh-add",
      "Nueva"
     ],
     [
      "[data-a=\"newPlaylist\"]",
      "Nueva"
     ]
    ],
    "else": "Temporizador nuevo"
   },
   "New library": "Biblioteca nueva",
   "New Media Playlist…": "Lista multimedia nueva…",
   "New playlist": "Lista nueva",
   "New Song or New Slides: from words, blank slides or files": "Canción o diapositivas nuevas: a partir de una letra, de diapositivas en blanco o de archivos",
   "New song": "Canción nueva",
   "Next": "Siguiente",
   "Next at the end of a song goes on to the next song": "Al final de una canción, Siguiente pasa a la siguiente canción",
   "Next slide": "Diapositiva siguiente",
   "Next track": "Pista siguiente",
   "No macros yet": "Aún no hay macros",
   "No media is on screen": "No hay ningún medio en pantalla",
   "No pictures or videos yet": "Aún no hay imágenes ni vídeos",
   "No props yet": "Aún no hay gráficos",
   "No song is open": "No hay ninguna canción abierta",
   "No songs here yet. Make one, import some, or drag songs onto this library’s name.": "Aún no hay canciones aquí. Crea una, importa algunas o arrastra canciones sobre el nombre de esta biblioteca.",
   "No timers yet": "Aún no hay temporizadores",
   "No tracks yet. Add music files from this computer.": "Aún no hay pistas. Añade archivos de música de este ordenador.",
   "Not connected to SoftPresenter. Trying again…": "No hay conexión con SoftPresenter. Reintentando…",
   "Notes": "Notas",
   "Nothing": "Nada",
   "Nothing found": "No se encontró nada",
   "Nothing on screen": "Nada en pantalla",
   "Nothing showing": "No se muestra nada",
   "Nothing to play": "Nada que reproducir",
   "Nothing to redo": "Nada que rehacer",
   "Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.": "Nada que contarte. Aquí llegan los problemas, las preguntas y lo que pasa fuera de la vista (algo añadido a otra lista, un archivo leído o guardado).",
   "Nothing to undo": "Nada que deshacer",
   "Notices": "Avisos",
   "Notices: A question is waiting: click to answer it": "Avisos: hay una pregunta esperando; haz clic para responder",
   "Notices: Something went wrong: click to see": "Avisos: algo ha fallado; haz clic para verlo",
   "Off": {
    "in": [
     [
      ".ui-sw",
      "No"
     ],
     [
      "#outAudience, #outStage",
      "No"
     ]
    ],
    "else": "No"
   },
   "ON": "SÍ",
   "On screen": "En pantalla",
   "ON SCREEN": "EN PANTALLA",
   "One language": "Un idioma",
   "Open": "Abrir",
   "Open a group of choices; go back": "Abrir un grupo de opciones; volver",
   "Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive": "Abrir Temporizadores, Mensajes, Gráficos, Macros, Escenario, Audio, VoxLive",
   "Or use the sample backgrounds": "O usa los fondos de ejemplo",
   "Order": "Orden",
   "Other languages": "Otros idiomas",
   "Password": "Contraseña",
   "Paste": "Pegar",
   "Paste Style": "Pegar estilo",
   "Pause": "Pausa",
   "Pick several in the left column: grow the pick, or pick them all": "Elegir varios en la columna izquierda: ampliar la selección o elegirlos todos",
   "Picture": "Imagen",
   "Pictures": "Imágenes",
   "Placeholder": "Hueco",
   "Play": "Reproducir",
   "Play on Announcements Layer": "Reproducir en la capa de anuncios",
   "Play the tracks in a random order": "Reproducir las pistas en orden aleatorio",
   "Play this track": "Reproducir esta pista",
   "Play through": "Continuo",
   "Playing": "Sonando",
   "Playlist": "Lista",
   "Playlists": "Listas",
   "Playlists and libraries": "Listas y bibliotecas",
   "Press / to search from anywhere": "Pulsa / para buscar desde cualquier sitio",
   "Prev": "Ant.",
   "Previous": "Anterior",
   "Previous slide": "Diapositiva anterior",
   "Previous track": "Pista anterior",
   "Props": "Gráficos",
   "Public domain": "Dominio público",
   "Publisher": "Editorial",
   "Push": "Empujar",
   "Put it on screen": "Mostrar en pantalla",
   "Quick Help": "Ayuda rápida",
   "Quick Help: switch it on, then point at anything to see what it does. For every key, press ?": "Ayuda rápida: actívala y señala cualquier cosa para ver qué hace. Para ver todas las teclas, pulsa ?",
   "Ready": "Listo",
   "Reconnecting…": "Reconectando…",
   "Redo": "Rehacer",
   "Remote": "Control",
   "Remote Control": "Control remoto",
   "Remove from Playlist": "Quitar de la lista",
   "Rename": "Renombrar",
   "Reorder or Remove…": "Reordenar o quitar…",
   "Reset": "Reiniciar",
   "Reveal": "Revelar",
   "Running the slides": "Las diapositivas",
   "s": "s",
   "Save": "Guardar",
   "Saved": "Guardados",
   "Scaling": "Tamaño",
   "Screen": "Pantalla",
   "Screens": "Pantallas",
   "Service": "Culto",
   "Service (⌥S)": "Culto (⌥S)",
   "Service, Bible (ready for a reference), Edit (in the app ⌘1 ⌘2 ⌘3; a browser keeps those)": "Culto, Biblia (lista para una referencia), Editar (en el programa ⌘1 ⌘2 ⌘3; un navegador se los queda)",
   "Settings": "Ajustes",
   "Settings are changed at the computer.": "Los ajustes se cambian en el ordenador.",
   "Shared by churches": "Compartidos por iglesias",
   "Show": "Mostrar",
   "Show Media": "Mostrar multimedia",
   "The Bible page at the computer has changed, so nothing was put on screen. Check the passage, then show it again.": "La página de la Biblia ha cambiado en el ordenador, así que no se ha mostrado nada. Comprueba el pasaje y vuelve a mostrarlo.",
   "Show keys on buttons": "Teclas en los botones",
   "Show that picture or video": "Mostrar esa imagen o ese vídeo",
   "Show the slides as": "Mostrar las diapositivas como",
   "Shuffle": "Aleatorio",
   "Sign In": "Iniciar sesión",
   "Sign Out": "Cerrar sesión",
   "Sign out of this device?": "¿Cerrar la sesión en este dispositivo?",
   "Sign Out of This Device…": "Cerrar sesión en este dispositivo…",
   "Signing in…": "Iniciando sesión…",
   "Size": "Tamaño",
   "Slide": "Diapositiva",
   "Slide size": "Tamaño de las diapositivas",
   "Slides": "Diapositivas",
   "Slides go on with": "Transición de diapositivas",
   "Slides…": "Diapositivas…",
   "Small": "Pequeño",
   "SoftPresenter forgets this device. Signing in again needs the password.": "SoftPresenter olvida este dispositivo. Para volver a entrar hará falta la contraseña.",
   "SoftPresenter Remote Control": "Control remoto de SoftPresenter",
   "Something went wrong: click to see": "Algo ha fallado: haz clic para verlo",
   "Song": "Canción",
   "Song Files…": "Archivos de canciones…",
   "Sound": "Sonido",
   "Split": "Dividir",
   "Stage": "Escenario",
   "Stage screens on or off (⇧⌘2)": "Pantallas del escenario: encender o apagar (⇧⌘2)",
   "Start": "Iniciar",
   "Start again from the beginning": "Volver a empezar desde el principio",
   "Start here": "Desde aquí",
   "Start or stop": "Iniciar o parar",
   "Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track": "Iniciar ese temporizador, mostrar ese mensaje o gráfico, ejecutar esa macro, poner el escenario en ese diseño, reproducir esa pista",
   "Start the video from where it is now, every time": "Empezar el vídeo desde donde está ahora, siempre",
   "Starts at": "Empieza",
   "Stay on the last picture": "Quedarse en la última imagen",
   "Stays on the Last Slide": "Se queda en la última diapositiva",
   "Stop": "Parar",
   "Swap": "Intercambiar",
   "Table": "Tabla",
   "Take off": "Quitar",
   "Take the video off the screen": "Quitar el vídeo de la pantalla",
   "Template": "Plantilla",
   "Test pattern:": "Patrón de prueba:",
   "The backdrop is set at the computer for now: Settings › Screens.": "Por ahora, el telón de fondo se elige en el ordenador: Ajustes › Pantallas.",
   "The computer didn't answer.": "El ordenador no respondió.",
   "The item above or below, picked at its first slide; in Bible, the verse before or after": "El elemento de arriba o de abajo; en Biblia, elegir el versículo anterior o siguiente",
   "The keys listed in Settings › Keys do what it says there. Any other key can be added.": "Las teclas de la lista de Ajustes › Teclas hacen lo que allí se indica. Se puede añadir cualquier otra tecla.",
   "The live tools": "Las herramientas en vivo",
   "The menu for the slide on screen": "El menú de la diapositiva que está en pantalla",
   "The picked slide or verse goes on screen (after a search, or ↑ ↓)": "La diapositiva o el versículo marcado pasa a pantalla (después de una búsqueda, o con ↑ ↓)",
   "The sample backgrounds are added at the computer for now: the media bin’s list, Add the Sample Backgrounds.": "Por ahora, los fondos de ejemplo se añaden en el ordenador: en la lista de la mediateca, Añadir los fondos de ejemplo.",
   "The video's sound, on or off": "El sonido del vídeo, activado o desactivado",
   "The video's volume": "El volumen del vídeo",
   "The volume videos play at is set at the computer for now.": "Por ahora, el volumen de los vídeos se ajusta en el ordenador.",
   "The whole video again": "El vídeo entero otra vez",
   "Theme": "Tema",
   "then 1–9": "luego 1 … 9",
   "Then clears": "Luego se quita",
   "This device is remembered once it signs in, until it is forgotten in Settings › Phone remote on the computer.": "Este dispositivo se recuerda en cuanto inicia sesión, hasta que lo olvides en Ajustes › Mando del móvil en el ordenador.",
   "This Device…": "Este dispositivo…",
   "This input’s sound, on or off": "Activa o desactiva el sonido de esta entrada",
   "This library has no songs yet.": "Esta biblioteca aún no tiene canciones.",
   "This list": "Esta lista (al pie tiene Teclas en los botones)",
   "This picture": "Esta imagen",
   "Timers": "Temporizadores",
   "track": "Pista",
   "Transition": "Transición",
   "Transitions": "Transiciones",
   "Translation": "Traducción",
   "Two languages": "Dos idiomas",
   "Type a message for the screens": "Escribe un mensaje para las pantallas",
   "Type the message first.": "Escribe primero el mensaje.",
   "Typing in a box: bold, italic, underlined, for the words selected (or the whole box)": "Al escribir en un cuadro: negrita, cursiva, subrayado, para el texto elegido (o todo el cuadro)",
   "Undo": "Deshacer",
   "Undo, redo": "Deshacer, rehacer",
   "Use as Backdrop": "Usar como telón de fondo",
   "Use it in": "Usar en",
   "Verse 1": "Estrofa 1",
   "Verse 2": "Estrofa 2",
   "Video": "Vídeo",
   "Video inputs are added at the computer for now.": "Por ahora, las entradas de vídeo se añaden en el ordenador.",
   "View": "Vista",
   "Volume": "Volumen",
   "Waiting for SoftPresenter": "Esperando a SoftPresenter",
   "Waiting for SoftPresenter to answer. Try again in a moment.": "Esperando la respuesta de SoftPresenter. Vuelve a intentarlo en un momento.",
   "When a track ends, go on to the next": "Al terminar una pista, pasar a la siguiente",
   "Where in the track": "Posición en la pista",
   "Where the message goes": "Adónde va el mensaje",
   "White": "Blanco",
   "Wipe": "Barrido",
   "With nothing on screen, move the pick; Space or Page Down or Enter puts it on": "Sin nada en pantalla, mueve la marca; Espacio, Av Pág o Intro la pone en pantalla",
   "Words": {
    "in": [
     [
      ".ui-sheet",
      "Texto"
     ]
    ],
    "else": "Letra"
   },
   "Words from Text…": "Letra desde texto…",
   "Words only": "Solo letra",
   "Words Only": "Solo letra",
   "Year": "Año",
   "Your languages": "Tus idiomas",
   "Zoom In": "Acercar",
   "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.": "Dejar que un teléfono, iPad o Mac muestre su pantalla se decide en el ordenador, no desde la página remota.",
   "There is no track to play. Add music at the computer.": "No hay ninguna pista para reproducir. Añade música en el ordenador.",
   "Not connected to SoftPresenter.": "No hay conexión con SoftPresenter.",
   "Find a song, a line of its words, or a Bible verse. Press / to start typing.": "Busca una canción, una línea de su letra o un versículo. Pulsa / para empezar a escribir.",
   "Open this item. Its slides show in the middle; nothing changes on screen.": "Abrir este elemento. Sus diapositivas aparecen en el centro; en pantalla no cambia nada.",
   "More to do with this.": "Más acciones para esto.",
   "Type to show only the items whose names have these letters.": "Escribe para ver solo los elementos cuyo nombre contiene estas letras.",
   "Put this slide on screen.": "Poner esta diapositiva en pantalla.",
   "Show this picture or video on the media layer, behind the words.": "Mostrar esta imagen o este vídeo en la capa multimedia, detrás de la letra.",
   "Choose what goes in this empty place in the playlist.": "Elige qué va en este lugar vacío de la lista.",
   "Change slides at once, with no fade.": "Cambia de diapositiva al instante, sin fundido.",
   "Fade from one slide to the next.": "Funde una diapositiva con la siguiente.",
   "How large the slides are drawn here.": "El tamaño con que se dibujan aquí las diapositivas.",
   "Which screens this preview shows: the audience’s or the stage’s.": "Qué pantallas muestra esta vista previa: las del público o las del escenario.",
   "Take everything off the screens.": "Quita todo de las pantallas.",
   "Put this timer back to its full time.": "Devuelve este temporizador a su tiempo completo.",
   "Type words to show once, without keeping them as a message.": "Escribe un texto para mostrarlo una vez, sin guardarlo como mensaje.",
   "Show this message on the screens, or take it off.": "Muestra este mensaje en las pantallas, o quítalo.",
   "Choose which audio playlist plays.": "Elige qué lista de audio suena.",
   "Move to another place in the track.": "Ve a otro punto de la pista.",
   "How loud the music plays.": "El volumen de la música.",
   "How long one track fades into the next": "Cuánto tarda una pista en fundirse con la siguiente",
   "Add music to this audio playlist.": "Añade música a esta lista de audio.",
   "Show or hide the playlist.": "Muestra u oculta la lista.",
   "Go back to the slide before.": "Vuelve a la diapositiva anterior.",
   "Go on to the next slide.": "Pasa a la siguiente diapositiva.",
   "At the End": "Al terminar",
   "Band": "Franja",
   "What the audience sees": "Lo que ve el público",
   "1 item": "1 elemento",
   "No slide on screen": "Ninguna diapositiva en pantalla",
   "words hidden": "texto oculto",
   "more of this slide": "más de esta diapositiva",
   "The end of this item": "Fin de este elemento",
   "The end of the service": "Fin del culto",
   "New Media Playlist": "Lista multimedia nueva",
   "This media playlist is empty. Add pictures or videos": "Esta lista multimedia está vacía. Añade imágenes o vídeos",
   "New notices": "Avisos nuevos",
   "Notices: New notices": "Avisos: avisos nuevos",
   "This media playlist is empty": "Esta lista multimedia está vacía",
   "Clicks here play on the Announcements layer": "Los clics aquí se reproducen en la capa de anuncios",
   "Clicks here play on Announcements; video inputs go behind the words": "Los clics van a los anuncios; las entradas de vídeo, detrás de la letra",
   "Plays on Announcements · over the slides": "Va a los anuncios · sobre las diapositivas",
   "1 step": "1 paso",
   "when SoftPresenter opens": "al abrir SoftPresenter",
   "Run": "Ejecutar",
   "Stays until taken off": "Hasta que se quite",
   "Play This Playlist": "Reproducir esta lista",
   "Muted": "Silenciado",
   "Sound back on": "Volver a activar el sonido",
   "Run this macro now": "Ejecutar esta macro ahora",
   "On stage": "En el escenario",
   "Switch the audience screens off?": "¿Apagar las pantallas del público?",
   "Switch the stage screens off?": "¿Apagar las pantallas del escenario?",
   "The congregation sees nothing on them until they are switched on again.": "La congregación no verá nada en ellas hasta que se vuelvan a encender.",
   "The people on the stage see nothing on them until they are switched on again.": "Los que están en el escenario no verán nada en ellas hasta que se vuelvan a encender.",
   "Switch Off": "Apagar",
   "Look Up": "Buscar",
   "Looked up": "Buscados",
   "Look it up": "Buscarlo",
   "A book, chapter and verse": "Un libro, un capítulo y un versículo",
   "Type a book, a chapter and a verse in any of the app’s languages, such as John 3:16 or Johannes 3,16. The verses come in the translations chosen at the computer.": "Escribe un libro, un capítulo y un versículo en cualquiera de los idiomas del programa, como Juan 3:16 o John 3:16. Los versículos salen en las traducciones elegidas en el ordenador.",
   "Tap to show it": "Toca para mostrarlo",
   "In the Service": "En el culto",
   "Open it in Service": "Abrir en Culto",
   "Next item": "Siguiente elemento",
   "Looking…": "Buscando…",
   "Open Again": "Abrir de nuevo",
   "Back": "Atrás",
   "Next goes on through the chapter:": "«Siguiente» sigue por el capítulo:",
   "Next:": "Siguiente:",
   "This is the end: Next changes nothing.": "Este es el final: «Siguiente» no cambia nada.",
   "Previous Track": "Pista anterior",
   "Next Track": "Pista siguiente",
   "Announcements": "Anuncios",
   "Type the Room’s Code": "Escribe el código de la sala",
   "Sign In with the Password": "Iniciar sesión con la contraseña",
   "Try Again": "Reintentar",
   "Another phone is running this room now": "Otro móvil está llevando esta sala ahora",
   "This phone was signed out when it joined. To run the room again, ask them to leave first: the room’s code comes back on its screen once nobody is running it.": "Al unirse el otro, se cerró la sesión de este móvil. Para volver a llevar la sala, pide primero a esa persona que salga: el código de la sala vuelve a la pantalla cuando nadie la lleva.",
   "This phone was signed out of the room": "Se cerró la sesión de este móvil en la sala",
   "The room’s admin let the room go. Its code is on the room’s screen again.": "El administrador de la sala la dejó libre. Su código está otra vez en la pantalla de la sala.",
   "The room was let go": "La sala quedó libre",
   "This phone was away for more than 10 minutes, so another phone could join with the room’s code.": "Este móvil estuvo ausente más de 10 minutos, así que otro móvil podía unirse con el código de la sala.",
   "You left the room": "Has salido de la sala",
   "To come back, use the code on the room’s screen.": "Para volver, usa el código de la pantalla de la sala.",
   "This phone isn’t running the room any more": "Este móvil ya no lleva la sala",
   "To run it again, use the code on the room’s screen.": "Para volver a llevarla, usa el código de la pantalla de la sala.",
   "The main desk has this room": "El ordenador principal lleva esta sala",
   "You can watch. The keys come back when the desk lets go.": "Puedes mirar. Los botones vuelven cuando el ordenador principal la deje libre.",
   "Room": "Sala",
   "This device is running this room’s screens. Settings, and deleting what is kept on the box, need the password.": "Este dispositivo lleva las pantallas de esta sala. Para los ajustes y para borrar lo guardado en el equipo de la sala hace falta la contraseña.",
   "Leave This Room": "Salir de esta sala",
   "This device stops running the room, and the room’s code comes back on its screen": "Este dispositivo deja de llevar la sala y su código vuelve a la pantalla",
   "For the room’s admin: everything, with settings": "Para el administrador de la sala: todo, con los ajustes",
   "Something is on the screen": "Hay algo en la pantalla",
   "Nobody can join this room while something is showing. If you leave now, the screen stays as it is until an admin clears it.": "Nadie puede unirse a esta sala mientras se muestre algo. Si sales ahora, la pantalla se queda como está hasta que un administrador la borre.",
   "Clear All and Leave": "Borrar todo y salir",
   "This phone couldn’t leave the room. Try again.": "Este móvil no pudo salir de la sala. Inténtalo de nuevo.",
   "SoftPresenter said no.": "SoftPresenter no lo aceptó.",
   "Back to Settings": "Volver a Ajustes",
   "Canva Sync": "Canva Sync",
   "The main computer keeps the screens. To run the room again, use the room’s code once it is back on the screen.": "Las pantallas siguen a cargo del ordenador principal. Para volver a llevar la sala, usa el código de la sala cuando vuelva a la pantalla.",
   "The file sent to this computer is deleted too. This can’t be undone.": "El archivo enviado a este ordenador también se elimina. No se puede deshacer.",
   "The file stays where it is on the computer. This can’t be undone.": "El archivo se queda donde está en el ordenador. No se puede deshacer.",
   "A camera or computer sending over NDI shows here as soon as it is there.": "Una cámara o un ordenador que envíe por NDI aparece aquí en cuanto esté disponible.",
   "NDI isn’t installed, so cameras and computers on the network don’t show here.": "NDI no está instalado, así que las cámaras y los ordenadores de la red no aparecen aquí.",
   "Not sending": "Sin emisión",
   "No signal": "Sin señal",
   "NDI not installed": "NDI sin instalar",
   "Looking for video inputs…": "Buscando entradas de vídeo…",
   "No video inputs yet": "Aún no hay entradas de vídeo",
   "Still looking on the network…": "La búsqueda en la red sigue en curso…",
   "New inputs show here by themselves": "Las entradas nuevas aparecen aquí automáticamente",
   "Install NDI…": "Instalar NDI…",
   "Already in the strip": "Ya está en la tira",
   "What the screens say. {Clock} is the time; {Timer: Name} is a timer.": "Lo que muestran las pantallas. {Clock} es la hora; {Timer: Name} es un temporizador.",
   "There is no such timer": "No existe ese temporizador",
   "It has a picture now": "Ahora tiene imagen",
   "Video input": "Entrada de vídeo",
   "Waiting for a picture": "Esperando una imagen",
   "No picture": "Sin imagen",
   "Waiting": "Esperando",
   "No picture now": "Ahora no tiene imagen",
   "iPhone, iPad or Mac screen": "Pantalla de iPhone, iPad o Mac",
   "AirPlay is off": "AirPlay desactivado",
   "An AirPlay box is on the screens now, so its picture will show at once, with its sound if the box has Sound on.": "Ahora hay un cuadro de AirPlay en las pantallas, así que su imagen aparecerá enseguida, con su sonido si el cuadro lo tiene activado.",
   "Waiting for a device": "Esperando un dispositivo",
   "AirPlay is switched off": "AirPlay está desactivado",
   "The main computer is in control of this room.": "La computadora principal controla esta sala.",
   "AT THE END": "AL FINAL",
   "STARTS AT": "EMPIEZA EN",
   "ENDS AT": "TERMINA EN",
   "STOP": "PARAR",
   "LOOP": "EN BUCLE",
   "NEXT": "SIGUIENTE",
   "Drag it into a playlist": "Arrástralo a una lista",
   "Import songs or slides": "Importar canciones o diapositivas",
   "Show a message": "Mostrar un mensaje",
   "Song libraries": "Bibliotecas de canciones",
   "The car with the lights on, please": "El coche con las luces encendidas, por favor",
   "This sample only has": "Esta muestra solo tiene",
   "Unmute": "Activar sonido",
   "VoxLive": "VoxLive",
   "Words once…": "Texto una vez…",
   "Books": "Libros",
   "History": "Historial",
   "Page": "Página",
   "Book": "Libro",
   "Old Testament": "Antiguo Testamento",
   "New Testament": "Nuevo Testamento",
   "Ch": "Cap.",
   "chapter": "capítulo",
   "· ⇧ for a passage": "· ⇧ para un pasaje",
   "Passages that were on screen are listed here, newest first.": "Aquí aparecen los pasajes que estuvieron en pantalla, los más recientes primero.",
   "John 3:16 · Пс 22 · or words": "Juan 3:16 · Пс 22 · o palabras",
   "Lists": "Listas",
   "Right-click for another playlist": "Clic derecho para otra lista",
   "Look up a passage and press Show to put it on screen.": "Busca un pasaje y pulsa «Mostrar» para ponerlo en pantalla.",
   "Tap a verse to show it.": "Toca un versículo para mostrarlo.",
   "Tap a verse, then tap it again to show it.": "Toca un versículo y tócalo otra vez para mostrarlo.",
   "Look up a passage, then click a verse to put it on screen.": "Busca un pasaje y haz clic en un versículo para ponerlo en pantalla.",
   "Look up a passage, then click a verse twice to put it on screen.": "Busca un pasaje y haz clic dos veces en un versículo para ponerlo en pantalla.",
   "Click a verse to put it on screen. Space and the arrows go on through the chapter.": "Haz clic en un versículo para ponerlo en pantalla. Espacio y las flechas siguen por el capítulo.",
   "Click a verse to pick it; click it again to put it on screen. Space and the arrows go on through the chapter.": "Haz clic en un versículo para elegirlo; otro clic en él lo pone en pantalla. Espacio y las flechas siguen por el capítulo.",
   "A double-click puts a slide on screen. Within the item already on screen, one click does; on the Bible page it always takes two.": "Un doble clic pone una diapositiva en pantalla. En el elemento que ya está en pantalla, basta un clic; en la página de la Biblia siempre son dos.",
   "As in SoftProjector. Within the item already on screen, one click still shows; on the Bible page it always takes two.": "Como en SoftProjector. En el elemento que ya está en pantalla, sigue bastando un clic; en la página de la Biblia siempre son dos.",
   "Enter puts up the verse with the ring; Space does too while nothing is on screen.": "Intro muestra el versículo enmarcado; Espacio también, mientras no haya nada en pantalla.",
   "Puts this verse on the screens. Where slides go up with a double-click, the first click rings it and the next puts it up.": "Pone este versículo en las pantallas. Si las diapositivas se muestran con doble clic, el primer clic lo enmarca y el siguiente lo muestra.",
   "SoftPresenter is older than this page. Load the page again.": "SoftPresenter es más antiguo que esta página. Vuelve a cargar la página.",
   "This passage reads differently now, so it wasn’t added. Check it, then add it again.": "Este pasaje se lee ahora de otra manera, así que no se añadió. Revísalo y vuelve a añadirlo.",
   "Verse": {
    "in": [
     [
      ".br-verses",
      "Versículo"
     ],
     [
      ".bkl-nums",
      "Vers."
     ]
    ],
    "else": "Verse"
   },
   "New Playlist…": "Lista nueva…",
   "Add to New Playlist…": "Añadir a una lista nueva…",
   "Name": "Nombre",
   "Remove": "Quitar",
   "Delete Playlist": "Eliminar lista",
   "Create": "Crear",
   "New Song": "Canción nueva",
   "New Slides": "Diapositivas nuevas",
   "Start with": "Empezar con",
   "Blank slides": "Diapositivas en blanco",
   "Main Theme": "Tema principal",
   "Loop to First Slide": "Repetir desde la primera diapositiva",
   "CCLI song number": "Número de canción CCLI",
   "Usual": "Habitual",
   "New audio playlist": "Lista de audio nueva",
   "In this playlist": "En esta lista",
   "Start from words you type or paste.": "Empezar con una letra que escribes o pegas.",
   "Start with one empty slide.": "Empezar con una diapositiva vacía.",
   "The song’s words, if you have them: a blank line starts a new slide.": "La letra de la canción, si la tienes: una línea en blanco empieza una diapositiva nueva.",
   "A line in square brackets starts a group; a blank line starts a new slide; -- before a line starts its translation.": "Una línea entre corchetes empieza un grupo; una línea en blanco empieza una diapositiva nueva; -- antes de una línea empieza su traducción.",
   "It starts with one slide. Add more, and what goes on them, in the Edit view.": "Empieza con una diapositiva. Añade más, y lo que va en ellas, en la vista Editar.",
   "Who wrote the song, for its copyright line.": "Quién escribió la canción, para su línea de derechos de autor.",
   "The song’s number in the CCLI catalogue, for its copyright line.": "El número de la canción en el catálogo de CCLI, para su línea de derechos de autor.",
   "New header": "Encabezado nuevo",
   "New placeholder": "Hueco nuevo",
   "What it keeps a place for": "Para qué guarda el sitio",
   "OK": "Aceptar",
   "Rename playlist": "Renombrar lista",
   "The songs theme": "El tema de las canciones",
   "Choose a song": "Elegir una canción",
   "No songs match": "Ninguna canción coincide",
   "Its songs stay in the library.": "Sus canciones se quedan en la biblioteca.",
   "Move up": "Subir",
   "Move down": "Bajar",
   "Nothing in this service yet.": "Todavía no hay nada en este culto.",
   "An empty slide to lay out yourself": "Una diapositiva vacía que compones a tu gusto",
   "Type or paste the words. They are split into slides and parts": "Escribe la letra o pégala. Se reparte en diapositivas y partes",
   "Its name in the library.": "Su nombre en la biblioteca.",
   "The theme its slides are drawn with.": "El tema con el que se dibujan las diapositivas.",
   "Make it and open its slides.": "Crear y abrir las diapositivas.",
   "Worship": {
    "in": [
     [
      "#askVal",
      "Alabanza"
     ]
    ],
    "else": "Worship"
   },
   "Sermon slides": {
    "in": [
     [
      "#askVal",
      "Diapositivas del sermón"
     ]
    ],
    "else": "Sermon slides"
   },
   "Sunday Morning": {
    "in": [
     [
      "#askVal",
      "Domingo por la mañana"
     ]
    ],
    "else": "Sunday Morning"
   },
   "Sunday Evening": {
    "in": [
     [
      "#askVal",
      "Domingo por la tarde"
     ]
    ],
    "else": "Sunday Evening"
   },
   "Changing songs, libraries and settings is done at the computer for now. Running the show and arranging playlists work from here.": "Por ahora, las canciones, las bibliotecas y los ajustes se cambian en el ordenador. Llevar la presentación y ordenar las listas sí se puede desde aquí.",
   "It is open now, so another playlist opens in its place.": "Ahora está abierta, así que se abre otra lista en su lugar.",
   "That changed since this page last showed it. Look again, then try.": "Eso ha cambiado desde la última vez que se mostró en esta página. Vuelve a mirar e inténtalo de nuevo.",
   "Undo at the computer puts this back.": "Con Deshacer, en el ordenador, vuelve a su sitio.",
   "The usual look": "El aspecto habitual",
   "Up": {
    "in": [
     [
      ".ph-ed-row",
      "Arriba"
     ]
    ],
    "else": "Up"
   },
   "Down": {
    "in": [
     [
      ".ph-ed-row",
      "Abajo"
     ]
    ],
    "else": "Down"
   },
   "Keep It Until Switched Back": "Mantenerla hasta volver atrás",
   "Show the screens in": "Mostrar las pantallas en",
   "Pick a song on the left to see its slides.": "Elige una canción a la izquierda para ver sus diapositivas.",
   "Place in the video": "Posición en el vídeo",
   "None": "Nada",
   "Change": "Cambiar",
   "Turn Off": "Apagar",
   "Turn On": "Encender",
   "On": "Sí",
   "After this song": "Después de esta canción",
   "After this": "Después",
   "Start Over": "Desde el inicio",
   "Paused": "En pausa",
   "Find a song": "Buscar una canción",
   "on screen": "en pantalla",
   "All messages": "Todos los mensajes",
   "All timers": "Todos los temporizadores",
   "Sound On": "Con sonido",
   "Sound Off": "Sin sonido",
   "Add": "Añadir",
   "Show All": "Mostrar todo",
   "Show the slide as after its last step": "Mostrar la diapositiva como tras su último paso"
  },
  "patterns": [
   {
    "re": "^Waiting for a picture from (.+)$",
    "to": "Esperando una imagen de {1}",
    "key": "page.input_waiting"
   },
   {
    "re": "^(\\d*(?:[05-9]|1[1-4])) steps$",
    "to": "{1} pasos",
    "key": "slides.tag.steps"
   },
   {
    "re": "^((?:\\d*[02-9])?[2-4]) steps$",
    "to": "{1} pasos",
    "key": "slides.tag.steps"
   },
   {
    "re": "^((?:\\d*[02-9])?1) steps$",
    "to": "{1} pasos",
    "key": "slides.tag.steps"
   },
   {
    "re": "^No picture from (.+)$",
    "to": "Sin imagen de {1}",
    "key": "page.input_none"
   },
   {
    "re": "^macOS kept SoftPresenter from reading these saved sign-ins: (.+?)\\. Nothing is lost\\. Press Try Again, and when macOS asks, choose Always Allow and type this Mac’s password\\. It asks once for each\\.$",
    "to": "macOS no dejó que SoftPresenter leyera estos inicios de sesión guardados: {1}. No se ha perdido nada. Pulsa Reintentar y, cuando macOS pregunte, elige «Permitir siempre» y escribe la contraseña de este Mac. Pregunta una vez por cada uno.",
    "key": "notices.keychain.denied_many"
   },
   {
    "re": "^macOS kept SoftPresenter from reading the saved sign-in for (.+?)\\. Nothing is lost\\. Press Try Again, and when macOS asks, choose Always Allow and type this Mac’s password\\.$",
    "to": "macOS no dejó que SoftPresenter leyera el inicio de sesión guardado de {1}. No se ha perdido nada. Pulsa Reintentar y, cuando macOS pregunte, elige «Permitir siempre» y escribe la contraseña de este Mac.",
    "key": "notices.keychain.denied_one"
   },
   {
    "re": "^Nothing was found for “(.+)”\\. Type a book, a chapter and a verse\\.$",
    "to": "No se encontró nada para “{1}”. Escribe un libro, un capítulo y un versículo.",
    "key": "page.bible.nothing"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then the next item$",
    "to": "{1} de duración · luego el siguiente elemento",
    "key": "page.media.long_next"
   },
   {
    "re": "^(.+) \\(⌥(\\d), then 1 to 9 for what is in it\\)$",
    "to": "{1t} (⌥{2}, luego del 1 al 9 para lo que contiene)",
    "key": "page.tool_tab.hint"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then clears$",
    "to": "{1} de duración · luego se quita",
    "key": "page.media.long_clears"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then stops$",
    "to": "{1} de duración · luego se detiene",
    "key": "page.media.long_stops"
   },
   {
    "re": "^(\\d+) items · click to play them round$",
    "to": "Elementos: {1} · haz clic para reproducirlos en bucle",
    "key": "page.slides.click_to_play"
   },
   {
    "re": "^(\\d+) items · tap to play them round$",
    "to": "Elementos: {1} · toca para reproducirlos en bucle",
    "key": "page.slides.tap_to_play"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · loops$",
    "to": "{1} de duración · en bucle",
    "key": "page.media.long_loops"
   },
   {
    "re": "^Delete (.+?) from the media bin\\?$",
    "to": "¿Eliminar {1} de la mediateca?",
    "key": "dialogs.delete_media"
   },
   {
    "re": "^Running SoftPresenter as (.+)$",
    "to": "Usando SoftPresenter como {1}",
    "key": "page.conn.as"
   },
   {
    "re": "^leaves after (\\d+(?:\\.\\d+)?)s$",
    "to": "se quita a los {1} s",
    "key": "page.message.leaves_after"
   },
   {
    "re": "^Clears itself after (\\d+)s$",
    "to": "Se quita solo a los {1} s",
    "key": "page.prop.clears_after"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long$",
    "to": "{1} de duración",
    "key": "page.media.long"
   },
   {
    "re": "^Add to “(.+)” as a Slide$",
    "to": "Añadir a “{1}” como diapositiva",
    "key": "page.media.add_as_slide"
   },
   {
    "re": "^Notices: (\\d+) need you$",
    "to": "Avisos: {1} te necesitan",
    "key": "page.notices.many"
   },
   {
    "re": "^(.+), (\\d+(?:\\.\\d+)?) s$",
    "to": "{1t}, {2} s",
    "key": "page.transition.comma_time"
   },
   {
    "re": "^Counts down from (.+?)$",
    "to": "Cuenta atrás desde {1}",
    "key": "tools.timer.down_from"
   },
   {
    "re": "^Add to Playlist “(.+)”$",
    "to": "Añadir a la lista “{1}”",
    "key": "page.media.add_to_playlist"
   },
   {
    "re": "^(.+) (\\d+(?:\\.\\d+)?)s$",
    "to": "{1t} {2} s",
    "key": "page.transition.time"
   },
   {
    "re": "^Notices: 1 needs you$",
    "to": "Avisos: 1 te necesita",
    "key": "page.notices.one"
   },
   {
    "re": "^CCLI Licence # (.+)$",
    "to": "Licencia CCLI n.º {1}",
    "key": "page.song.ccli"
   },
   {
    "re": "^Step (.+?) of (.+?)$",
    "to": "Paso {1} de {2}",
    "key": "right.preview.build"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?) s$",
    "to": "{1} s",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?)s$",
    "to": "{1} s",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(.+?) libraries$",
    "to": "{1} bibliotecas",
    "key": "setup.ready.libraries"
   },
   {
    "re": "^(.+) · details$",
    "to": "{1} · detalles",
    "key": "page.song.details"
   },
   {
    "re": "^(\\d+) of (\\d+)$",
    "to": "{1} de {2}",
    "key": "slides.tag.step_of"
   },
   {
    "re": "^Bible · (.+)$",
    "to": "Biblia · {1}",
    "key": "page.find.bible_tag"
   },
   {
    "re": "^Add to (.+?)$",
    "to": "Añadir a {1}",
    "key": "left.song.add_to"
   },
   {
    "re": "^(.+?) tracks$",
    "to": "{1} pistas",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^(.+?) slides$",
    "to": "{1} diapositivas",
    "key": "edit.slides.dragged"
   },
   {
    "re": "^Song · (.+)$",
    "to": "Canción · {1}",
    "key": "find.tag.song_group"
   },
   {
    "re": "^(.+?) items$",
    "to": "{1} elementos",
    "key": "media.items"
   },
   {
    "re": "^(.+?) songs$",
    "to": "{1} canciones",
    "key": "integrations.songbooks.songs"
   },
   {
    "re": "^(.+?) track$",
    "to": "{1} pista",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Start (.+?)$",
    "to": "Iniciar {1}",
    "key": "tools.steps.timer_start"
   },
   {
    "re": "^(\\d+) steps$",
    "to": "{1} pasos",
    "key": "page.macro.steps"
   },
   {
    "re": "^(.+?) verse$",
    "to": "{1} versículo",
    "key": "biblepage.found.verses"
   },
   {
    "re": "^(\\d+) verses$",
    "to": "{1} versículos",
    "key": "biblepage.found.verses"
   },
   {
    "re": "^(.+?) video$",
    "to": "{1} vídeo",
    "key": "notices.pack.videos_plain"
   },
   {
    "re": "^Delete “(.+)”\\?$",
    "to": "¿Eliminar “{1}”?",
    "key": "page.playlist.delete_ask"
   },
   {
    "re": "^Remove (\\d+) Items from Playlist$",
    "to": "Quitar {1} elementos de la lista",
    "key": "left.item.remove_many"
   },
   {
    "re": "^Move (\\d+) Up$",
    "to": "Subir los {1}",
    "key": "left.item.move_up_many"
   },
   {
    "re": "^Move (\\d+) Down$",
    "to": "Bajar los {1}",
    "key": "left.item.move_down_many"
   },
   {
    "re": "^Another playlist has the same name\\. This one is number (\\d+) in the list; items in it: (\\d+)\\.$",
    "to": "Otra lista se llama igual. Esta es la número {1}; elementos que contiene: {2}.",
    "key": "page.playlist.which_of_two"
   },
   {
    "re": "^1 step$",
    "to": "1 paso",
    "key": "slides.tag.steps"
   }
  ],
  "keys": {
   "Shift": "Mayús"
  },
  "format": {
   "decimal": ",",
   "group": ".",
   "group_from": 5,
   "quote_open": "“",
   "quote_close": "”"
  }
 },
 "ru": {
  "exact": {
   "+1 s": "+1 С",
   "+10 s": "+10 С",
   "−1 s": "−1 С",
   "−10 s": "−10 С",
   "1 song": "1 песня",
   "A Bible passage…": "Отрывок из Библии…",
   "A header…": "Заголовок…",
   "A Library Folder…": "Папка библиотеки…",
   "A media playlist": "Медиасписок",
   "A note for the people on stage": "Заметка для тех, кто на сцене",
   "A picture": "Картинка",
   "A picture or video": "Картинка или видео",
   "A placeholder…": "Пустое место…",
   "A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.": "Список — это порядок служения: песни, отрывки из Библии, картинки и видео, в том порядке, в каком они идут.",
   "A question is waiting: click to answer it": "Есть вопрос: нажмите, чтобы ответить",
   "a service, in order": "служение, по порядку",
   "A small tag beside each button with its key. Also in Settings › Keys.": "Маленькая метка с клавишей возле каждой кнопки. Также в разделе Настройки › Клавиши.",
   "A Song Bundle…": "Пакет песен…",
   "A song…": "Песня…",
   "A Table": "Таблица",
   "A video": "Видео",
   "A video that plays again from its start": "Видео, которое играет снова с начала",
   "A–Z": "А–Я",
   "Actions": "Действия",
   "Add a Bible passage": "Добавить отрывок из Библии",
   "Add a header": "Добавить заголовок",
   "Add a live video input: a camera or computer sending over NDI, or an iPhone, iPad or Mac screen": "Добавить видеовход для прямого показа: камеру или компьютер, передающий по NDI, или экран iPhone, iPad или Mac",
   "Add a song": "Добавить песню",
   "Add a track to this playlist": "Добавьте трек в этот список",
   "Add a video input": "Добавить видеовход",
   "Add Media": "Добавить медиа",
   "Add pictures or videos": "Добавить картинки или видео",
   "Add pictures or videos from this computer": "Добавить картинки или видео с этого компьютера",
   "Add pictures or videos to show behind the words": "Добавьте картинки или видео, чтобы показывать их за словами",
   "Add Slide": "Добавить слайд",
   "Add songs": "Добавить песни",
   "Add the Sample Backgrounds": "Добавить образцы фонов",
   "Add to playlist": "Добавить в список",
   "Add to Playlist": "Добавить в список",
   "Add tracks": "Добавить треки",
   "Add Video Input": "Добавить вход",
   "Adding music is done at the computer for now.": "Музыка пока добавляется за компьютером.",
   "Adding pictures and videos from here comes with the next step. Add them at the computer for now.": "Добавлять картинки и видео отсюда можно будет на следующем этапе. Пока добавляйте их за компьютером.",
   "Advanced": {
    "in": [
     [
      ".st-navg",
      "Дополнительно"
     ]
    ],
    "else": "Другие"
   },
   "All Media": "Все медиа",
   "All slides": "Все слайды",
   "All verses": "Все стихи",
   "All Songs": "Все песни",
   "Also on screen:": "Также на экране:",
   "An empty place": "Пустое место",
   "Announce": "Объявления",
   "Another…": "Другой…",
   "Arrangement": "Порядок исполнения: петь части песни в другом порядке",
   "Artist": "Исполнитель",
   "As listed": "Как в библиотеке",
   "At the end": "В конце",
   "At the end of a song, Next": "В конце песни кнопка «Далее»",
   "Audience": "Зал",
   "Audience screens on or off (⇧⌘1)": "Экраны для зала: включить или выключить (⇧⌘1)",
   "Audience screens, stage screens, on or off": "Экраны для зала, экраны для сцены: вкл. или выкл.",
   "Audio": "Аудио",
   "Audio playlist": "Аудиосписок",
   "Author": "Автор",
   "Back 15 seconds": "Назад на 15 секунд",
   "Back to Screen": "Назад к экрану",
   "Back to Service": "Назад к служению",
   "Back to where the video starts": "Вернуться туда, где видео начинается",
   "Bible": "Библия",
   "Bible, too (Bold while editing a slide)": "Тоже Библия (при правке слайда — жирный)",
   "Bibles": "Библии",
   "Blinds": "Жалюзи",
   "Built in": "Встроенная",
   "Built-in": "Встроенная",
   "Cancel": "Отмена",
   "CCLI Song #": "Номер CCLI",
   "Change it": "Изменить",
   "Changing things": "Изменения",
   "Checkerboard": "Шахматы",
   "Choose": "Выбрать",
   "Choose a library or playlist (⌘P)": "Выберите список или библиотеку (⌘P)",
   "Choose a song…": "Выбрать песню…",
   "Choose which media the strip shows": "Выберите, какие медиа показать на полосе",
   "Choosing from the menu bar is done at the computer, not from the remote page.": "Выбор в строке меню делается за компьютером, а не со страницы пульта.",
   "Choosing the stage layouts": "Выбор макетов сцены",
   "Chorus": "Припев",
   "Clear": {
    "in": [
     [
      ".vd",
      "УБРАТЬ"
     ]
    ],
    "else": "Очистить"
   },
   "CLEAR": {
    "in": [
     [
      ".video-points",
      "УБРАТЬ"
     ]
    ],
    "else": "ПУСТО"
   },
   "Clear All": "Очистить всё",
   "Clear everything": "Очистить всё",
   "Clear from the screen": "Убрать с экрана",
   "Clear it": "Убрать",
   "Clear the slide, media, props, audio or messages: the layer keys under the preview": "Убрать слайд, медиа, накладки, аудио или сообщения: кнопки слоёв под предпросмотром",
   "Clearing": "Очистка",
   "Click to show it": "Нажмите, чтобы показать",
   "Clock": "Часы",
   "Close": "Закрыть",
   "Colour bars": "Полосы",
   "comes to the remote page with the next step. Use the computer for now.": "появится на странице пульта на следующем этапе. Пока пользуйтесь компьютером.",
   "Connect": "Подключить",
   "Connect Again": "Подключиться снова",
   "Connected": "Подключено",
   "Connecting…": "Подключение…",
   "Continuous": "Подряд",
   "Controls": "Управление",
   "Copy": "Копировать",
   "Copy Style": "Копировать стиль",
   "Copy, cut, paste the picked slides (objects in Edit)": "Копировать, вырезать, вставить выбранные слайды (в Редакторе — объекты)",
   "Could not sign in.": "Не удалось войти.",
   "Crossfade": "Переход",
   "Cut": {
    "in": [
     [
      "#foot",
      "Сразу"
     ]
    ],
    "else": "Вырезать"
   },
   "Delete": {
    "in": [
     [
      ".ui-keys",
      "Delete"
     ]
    ],
    "else": "Удалить"
   },
   "Delete Song from Library…": "Удалить песню из библиотеки…",
   "Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist’s items); songs in a library, pictures in the bin and screens ask first": "Удалить выбранное: то, что возвращает «Отменить», удаляется сразу (пункты списка, слайды, пункты медиасписка); песни в библиотеке, картинки в корзине и экраны сначала спрашивают",
   "Delete…": "Удалить…",
   "Details": "Сведения: автор песни, издатель и номер CCLI",
   "Disable": "Отключить слайд",
   "Disconnected at the computer: click to connect again": "Отключено на компьютере: нажмите, чтобы подключиться снова",
   "Disconnected at the computer.": "Отключено на компьютере.",
   "Dissolve": "Плавно",
   "Done": "Готово",
   "Door": "Двери",
   "Drag it into a playlist or a library": "Перетащите в список или в библиотеку",
   "Drag to give the media more rows, or fewer": "Потяните, чтобы дать медиа больше рядов или меньше",
   "Duplicate": "Дублировать",
   "Edit": {
    "in": [
     [
      "#modes",
      "Редактор"
     ]
    ],
    "else": "Изменить"
   },
   "Edit this slide": "Изменить этот слайд",
   "Edit Words": "Изменить слова",
   "End here": "Конец здесь",
   "End the video where it is now, every time": "Заканчивать видео на этом месте каждый раз",
   "Ends at": "Конец",
   "English": "на английском",
   "Every other transition": "Все остальные переходы и их длительность",
   "every song you keep": "все ваши песни",
   "Exporting is done at the computer for now.": "Экспорт пока делается за компьютером.",
   "Fade": "Затухание",
   "Fade Black": "Через чёрный",
   "Fade White": "Через белый",
   "File": {
    "in": [
     [
      ".vd",
      "ФАЙЛ"
     ]
    ],
    "else": "Файл"
   },
   "Fill with Song…": "Заполнить песней…",
   "Filter": "Фильтр",
   "Find a song, a line or a verse": "Найти песню, строку или стих",
   "Find a song, a line, or a verse": "Найти песню, строку или стих",
   "Find a Song": "Найти песню",
   "First slide of the song, or verse in Bible": "Первый слайд песни или первый стих в Библии",
   "Flip": "Переворот",
   "Fly In": "Влёт",
   "Folders become libraries": "Папки становятся библиотеками",
   "Forward 15 seconds": "Вперёд на 15 секунд",
   "Free songbooks are added at the computer for now.": "Бесплатные сборники пока добавляются за компьютером.",
   "Free Songbooks…": "Бесплатные сборники…",
   "Go to Next": "Переход дальше",
   "Go to the next item": "Перейти к следующему пункту",
   "Go to the slide on screen": "Перейти к слайду, который на экране",
   "Goes On to the Next Song": "Переходит к следующей песне",
   "Going places": "Переходы",
   "Gone": {
    "in": [
     [
      ".vd",
      "ПРОШЛО"
     ]
    ],
    "else": "Удалено"
   },
   "Grid": "Сетка",
   "Group": "Часть",
   "Hide": "Скрыть",
   "Hide the media strip": "Скрыть полосу медиа",
   "Hot Key…": "Горячая клавиша…",
   "How slides and media go on screen": "Как слайды и медиа появляются на экране",
   "How the slides are drawn here": "Как здесь выглядят слайды",
   "Import Folder…": "Импорт папки…",
   "Import Songs": "Импорт песен",
   "Import…": "Импорт…",
   "Importing a folder of songs is done at the computer for now.": "Папка с песнями пока импортируется за компьютером.",
   "In Edit: a new text box, duplicate, pick everything": "В Редакторе: новый текстовый блок, дублировать, выбрать всё",
   "In Edit: nudge the picked object (Shift for one pixel)": "В Редакторе: сдвинуть выбранный объект (с Shift — на один пиксель)",
   "Install": "Установить",
   "Install from File…": "Установить из файла…",
   "Iris": "Диафрагма",
   "is empty": "— пустой список",
   "Jump": "Перемотка",
   "Jump to a group (C for the chorus), or a slide’s own hot key": "Перейти к части (C — припев) или по собственной горячей клавише слайда",
   "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)": "Играть, пока не остановят: после последнего трека начать снова с первого (если «Подряд» выключено — повторять этот трек)",
   "Keys": "Клавиши",
   "Label": "Метка",
   "Languages": "Языки",
   "Large": "Большой",
   "Last slide of the song, or verse in Bible": "Последний слайд песни или последний стих в Библии",
   "Layout": "Макет",
   "Length": "Длительность",
   "Library": "Библиотека",
   "List": "Список",
   "Longest": "Самые длинные",
   "Look a passage up, then Add to playlist": "Найдите отрывок, затем нажмите «Добавить в список»",
   "Looking up the Bible comes to the remote page with the next step. Use the Bible page at the computer for now.": "Поиск по Библии появится на странице пульта на следующем этапе. Пока пользуйтесь страницей Библии на компьютере.",
   "Loop": {
    "in": [
     [
      ".lv-audio",
      "Повтор"
     ]
    ],
    "else": "По кругу"
   },
   "Loops": {
    "in": [
     [
      ".vd, .vd-handle",
      "По кругу"
     ]
    ],
    "else": "По кругу"
   },
   "Lower third": "Нижняя треть",
   "Macros": "Макросы",
   "Main": "Основная",
   "Media": "Медиа",
   "Media goes on with": "Переход для медиа",
   "Media Playlists": "Медиасписки",
   "Medium": "Средний",
   "Menus and windows": "Меню и окна",
   "Message": "Сообщение",
   "Messages": "Сообщения",
   "More": "Ещё",
   "Move": "Перемещаться",
   "Move Down": "Переместить вниз",
   "Move Earlier": "Раньше",
   "Move In": "Въезд",
   "Move Later": "Позже",
   "Move Up": "Переместить вверх",
   "Mute": "Выключить звук",
   "New": {
    "in": [
     [
      ".sh-add",
      "Создать"
     ],
     [
      "[data-a=\"newPlaylist\"]",
      "Новый"
     ]
    ],
    "else": "Новый таймер"
   },
   "New library": "Новая библиотека",
   "New Media Playlist…": "Новый медиасписок…",
   "New playlist": "Новый список",
   "New Song or New Slides: from words, blank slides or files": "Новая песня или слайды: из текста, пустых слайдов или файлов",
   "New song": "Новая песня",
   "Next": "Далее",
   "Next at the end of a song goes on to the next song": "«Далее» в конце песни переходит к следующей песне",
   "Next slide": "Следующий слайд",
   "Next track": "Следующий трек",
   "No macros yet": "Макросов пока нет",
   "No media is on screen": "На экране нет медиа",
   "No pictures or videos yet": "Картинок и видео пока нет",
   "No props yet": "Накладок пока нет",
   "No song is open": "Песня не открыта",
   "No songs here yet. Make one, import some, or drag songs onto this library’s name.": "Здесь пока нет песен. Создайте песню, импортируйте или перетащите песни на название этой библиотеки.",
   "No timers yet": "Таймеров пока нет",
   "No tracks yet. Add music files from this computer.": "Треков пока нет. Добавьте музыкальные файлы с этого компьютера.",
   "Not connected to SoftPresenter. Trying again…": "Нет связи с SoftPresenter. Пробуем снова…",
   "Notes": "Заметки",
   "Nothing": "Ничего",
   "Nothing found": "Ничего не найдено",
   "Nothing on screen": "Ничего нет на экране",
   "Nothing showing": "Ничего не показано",
   "Nothing to play": "Нечего играть",
   "Nothing to redo": "Нечего повторять",
   "Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.": "Пока сообщать нечего. Сюда приходят неполадки, вопросы и то, что происходит вне поля зрения (добавлено в другой список, файл прочитан или записан).",
   "Nothing to undo": "Нечего отменять",
   "Notices": "Уведомления",
   "Notices: A question is waiting: click to answer it": "Уведомления: вопрос ждёт ответа — нажмите, чтобы ответить",
   "Notices: Something went wrong: click to see": "Уведомления: что-то пошло не так — нажмите, чтобы посмотреть",
   "Off": {
    "in": [
     [
      ".ui-sw",
      "Выкл"
     ],
     [
      "#outAudience, #outStage",
      "Выкл"
     ]
    ],
    "else": "Выкл"
   },
   "ON": "ВКЛ",
   "On screen": "На экране",
   "ON SCREEN": "НА ЭКРАНЕ",
   "One language": "Один язык",
   "Open": "Открыть",
   "Open a group of choices; go back": "Открыть группу пунктов; назад",
   "Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive": "Открыть Таймеры, Сообщения, Накладки, Макросы, Сцену, Аудио, VoxLive",
   "Or use the sample backgrounds": "Или возьмите образцы фонов",
   "Order": "Порядок",
   "Other languages": "Другие языки",
   "Password": "Пароль",
   "Paste": "Вставить",
   "Paste Style": "Вставить стиль",
   "Pause": "Пауза",
   "Pick several in the left column: grow the pick, or pick them all": "Выбрать несколько в левой колонке: расширить выбор или выбрать всё",
   "Picture": "Картинка",
   "Pictures": "Картинки",
   "Placeholder": "Пустое место",
   "Play": "Воспроизвести",
   "Play on Announcements Layer": "Показать на слое объявлений",
   "Play the tracks in a random order": "Воспроизводить треки в случайном порядке",
   "Play this track": "Воспроизвести этот трек",
   "Play through": "Подряд",
   "Playing": "Играет",
   "Playlist": "Список",
   "Playlists": "Списки",
   "Playlists and libraries": "Списки и библиотеки",
   "Press / to search from anywhere": "Нажмите /, чтобы искать откуда угодно",
   "Prev": "Назад",
   "Previous": "Назад",
   "Previous slide": "Предыдущий слайд",
   "Previous track": "Предыдущий трек",
   "Props": "Накладки",
   "Public domain": "Общественное достояние",
   "Publisher": "Издатель",
   "Push": "Выталкивание",
   "Put it on screen": "Показать на экране",
   "Quick Help": "Быстрая справка",
   "Quick Help: switch it on, then point at anything to see what it does. For every key, press ?": "Быстрая справка: включите её и наведите указатель на что угодно, чтобы узнать, что это делает. Все клавиши — нажмите ?",
   "Ready": "Готово",
   "Reconnecting…": "Переподключение…",
   "Redo": "Повторить",
   "Remote": "Пульт",
   "Remote Control": "Удалённое управление",
   "Remove from Playlist": "Убрать из списка",
   "Rename": "Переименовать",
   "Reorder or Remove…": "Переставить или убрать…",
   "Reset": "Сбросить",
   "Reveal": "Открытие",
   "Running the slides": "Показ слайдов",
   "s": "с",
   "Save": "Сохранить",
   "Saved": "Сохранённые",
   "Scaling": "Масштаб",
   "Screen": "Экран",
   "Screens": "Экраны",
   "Service": "Служение",
   "Service (⌥S)": "Служение (⌥S)",
   "Service, Bible (ready for a reference), Edit (in the app ⌘1 ⌘2 ⌘3; a browser keeps those)": "Служение, Библия (готова к вводу ссылки), Редактор (в приложении ⌘1 ⌘2 ⌘3; в браузере они заняты)",
   "Settings": "Настройки",
   "Settings are changed at the computer.": "Настройки меняются за компьютером.",
   "Shared by churches": "Ими поделились церкви",
   "Show": "Показать",
   "Show Media": "Показать медиа",
   "The Bible page at the computer has changed, so nothing was put on screen. Check the passage, then show it again.": "Страница Библии на компьютере изменилась, поэтому на экран ничего не выведено. Проверьте отрывок и покажите его ещё раз.",
   "Show keys on buttons": "Клавиши на кнопках",
   "Show that picture or video": "Показать эту картинку или видео",
   "Show the slides as": "Показать слайды как",
   "Shuffle": "Вперемешку",
   "Sign In": "Войти",
   "Sign Out": "Выйти",
   "Sign out of this device?": "Выйти на этом устройстве?",
   "Sign Out of This Device…": "Выйти на этом устройстве…",
   "Signing in…": "Вход…",
   "Size": "Размер",
   "Slide": "Слайд",
   "Slide size": "Размер слайдов",
   "Slides": "Слайды",
   "Slides go on with": "Переход для слайдов",
   "Slides…": "Слайды…",
   "Small": "Маленький",
   "SoftPresenter forgets this device. Signing in again needs the password.": "SoftPresenter забудет это устройство. Чтобы войти снова, понадобится пароль.",
   "SoftPresenter Remote Control": "Пульт SoftPresenter",
   "Something went wrong: click to see": "Что-то пошло не так: нажмите, чтобы посмотреть",
   "Song": "Песня",
   "Song Files…": "Файлы песен…",
   "Sound": "Звук",
   "Split": "Разделение",
   "Stage": "Сцена",
   "Stage screens on or off (⇧⌘2)": "Экраны для сцены: включить или выключить (⇧⌘2)",
   "Start": "Старт",
   "Start again from the beginning": "Начать заново с начала",
   "Start here": "Начало здесь",
   "Start or stop": "Запустить или остановить",
   "Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track": "Запустить этот таймер, показать это сообщение или накладку, выполнить этот макрос, переключить сцену на этот макет, включить этот трек",
   "Start the video from where it is now, every time": "Начинать видео с этого места каждый раз",
   "Starts at": "Начало",
   "Stay on the last picture": "Остаться на последнем кадре",
   "Stays on the Last Slide": "Остаётся на последнем слайде",
   "Stop": "Стоп",
   "Swap": "Обмен",
   "Table": "Таблица",
   "Take off": "Убрать",
   "Take the video off the screen": "Убрать видео с экрана",
   "Template": "Шаблон",
   "Test pattern:": "Тестовая картинка:",
   "The backdrop is set at the computer for now: Settings › Screens.": "Заставка пока выбирается за компьютером: Настройки › Экраны.",
   "The computer didn't answer.": "Компьютер не ответил.",
   "The item above or below, picked at its first slide; in Bible, the verse before or after": "Пункт выше или ниже; в Библии — стих до или после",
   "The keys listed in Settings › Keys do what it says there. Any other key can be added.": "Клавиши из списка Настройки › Клавиши делают то, что там указано. Можно добавить любую другую клавишу.",
   "The live tools": "Инструменты показа",
   "The menu for the slide on screen": "Меню слайда, который на экране",
   "The picked slide or verse goes on screen (after a search, or ↑ ↓)": "Выбранный слайд или стих выходит на экран (после поиска или ↑ ↓)",
   "The sample backgrounds are added at the computer for now: the media bin’s list, Add the Sample Backgrounds.": "Образцы фонов пока добавляются за компьютером: в списке медиатеки, «Добавить образцы фонов».",
   "The video's sound, on or off": "Звук видео: включён или выключен",
   "The video's volume": "Громкость видео",
   "The volume videos play at is set at the computer for now.": "Громкость видео пока настраивается за компьютером.",
   "The whole video again": "Снова видео целиком",
   "Theme": "Тема",
   "then 1–9": "затем 1 … 9",
   "Then clears": "Затем уйдёт с экрана",
   "This device is remembered once it signs in, until it is forgotten in Settings › Phone remote on the computer.": "Это устройство запоминается после входа, пока его не забудут на компьютере: Настройки › Пульт на телефоне.",
   "This Device…": "Это устройство…",
   "This input’s sound, on or off": "Включить или выключить звук этого входа",
   "This library has no songs yet.": "В этой библиотеке пока нет песен.",
   "This list": "Этот список (внизу — «Клавиши на кнопках»)",
   "This picture": "Эта картинка",
   "Timers": "Таймеры",
   "track": "Трек",
   "Transition": "Переход",
   "Transitions": "Переходы",
   "Translation": "Перевод",
   "Two languages": "Два языка",
   "Type a message for the screens": "Напишите сообщение для экранов",
   "Type the message first.": "Сначала введите сообщение.",
   "Typing in a box: bold, italic, underlined, for the words selected (or the whole box)": "При вводе в блоке: жирный, курсив, подчёркнутый — для выбранных слов (или всего блока)",
   "Undo": "Отменить",
   "Undo, redo": "Отменить, повторить",
   "Use as Backdrop": "Сделать заставкой",
   "Use it in": "Использовать в",
   "Verse 1": "Куплет 1",
   "Verse 2": "Куплет 2",
   "Video": "Видео",
   "Video inputs are added at the computer for now.": "Видеовходы пока добавляются за компьютером.",
   "View": "Вид",
   "Volume": "Громкость",
   "Waiting for SoftPresenter": "Ждём SoftPresenter",
   "Waiting for SoftPresenter to answer. Try again in a moment.": "Ждём ответа SoftPresenter. Попробуйте ещё раз через минуту.",
   "When a track ends, go on to the next": "Когда трек кончится, перейти к следующему",
   "Where in the track": "Место в треке",
   "Where the message goes": "Куда идёт сообщение",
   "White": "Белый",
   "Wipe": "Шторка",
   "With nothing on screen, move the pick; Space or Page Down or Enter puts it on": "Когда на экране пусто, выбрать слайд; пробел, Page Down или Enter выводит его на экран",
   "Words": {
    "in": [
     [
      ".ui-sheet",
      "Слова"
     ]
    ],
    "else": "Слова"
   },
   "Words from Text…": "Слова из текста…",
   "Words only": "Только слова",
   "Words Only": "Только слова",
   "Year": "Год",
   "Your languages": "Ваши языки",
   "Zoom In": "Приближение",
   "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.": "Разрешить телефону, iPad или Mac показывать свой экран можно только за компьютером, а не со страницы пульта.",
   "There is no track to play. Add music at the computer.": "Нет трека для воспроизведения. Добавьте музыку за компьютером.",
   "Not connected to SoftPresenter.": "Нет связи с SoftPresenter.",
   "Find a song, a line of its words, or a Bible verse. Press / to start typing.": "Найдите песню, строку её текста или стих Библии. Нажмите /, чтобы начать ввод.",
   "Open this item. Its slides show in the middle; nothing changes on screen.": "Открыть этот пункт. Его слайды появятся посередине; на экране ничего не изменится.",
   "More to do with this.": "Другие действия с этим.",
   "Type to show only the items whose names have these letters.": "Введите буквы, чтобы показать только названия, в которых они есть.",
   "Put this slide on screen.": "Показать этот слайд на экране.",
   "Show this picture or video on the media layer, behind the words.": "Показать эту картинку или видео на слое медиа, за словами.",
   "Choose what goes in this empty place in the playlist.": "Выберите, что будет на этом пустом месте в списке.",
   "Change slides at once, with no fade.": "Слайды сменяются сразу, без перехода.",
   "Fade from one slide to the next.": "Плавный переход от слайда к слайду.",
   "How large the slides are drawn here.": "Размер слайдов в этом окне.",
   "Which screens this preview shows: the audience’s or the stage’s.": "Какие экраны показывает этот предпросмотр: зала или сцены.",
   "Take everything off the screens.": "Убрать всё с экранов.",
   "Put this timer back to its full time.": "Вернуть таймер к полному времени.",
   "Type words to show once, without keeping them as a message.": "Напечатайте слова, чтобы показать их один раз, не сохраняя как сообщение.",
   "Show this message on the screens, or take it off.": "Показать это сообщение на экранах или убрать его.",
   "Choose which audio playlist plays.": "Выберите, какой аудиосписок играет.",
   "Move to another place in the track.": "Перейти к другому месту трека.",
   "How loud the music plays.": "Громкость музыки.",
   "How long one track fades into the next": "Сколько длится плавный переход одного трека в следующий",
   "Add music to this audio playlist.": "Добавить музыку в этот аудиосписок.",
   "Show or hide the playlist.": "Показать или скрыть список.",
   "Go back to the slide before.": "Вернуться к предыдущему слайду.",
   "Go on to the next slide.": "Перейти к следующему слайду.",
   "At the End": "В конце",
   "Band": "Полоса",
   "What the audience sees": "Что видит зал",
   "1 item": "1 пункт",
   "No slide on screen": "На экране нет слайда",
   "words hidden": "текст скрыт",
   "more of this slide": "продолжение слайда",
   "The end of this item": "Конец этого пункта",
   "The end of the service": "Конец служения",
   "New Media Playlist": "Новый медиасписок",
   "This media playlist is empty. Add pictures or videos": "Этот медиасписок пуст. Добавьте картинки или видео",
   "New notices": "Новые уведомления",
   "Notices: New notices": "Уведомления: новые уведомления",
   "This media playlist is empty": "Этот медиасписок пуст",
   "Clicks here play on the Announcements layer": "Нажатия здесь — на слой объявлений",
   "Clicks here play on Announcements; video inputs go behind the words": "Нажатия — на слой объявлений; видеовходы — за словами",
   "Plays on Announcements · over the slides": "На слой объявлений · поверх слайдов",
   "1 step": "1 шаг",
   "when SoftPresenter opens": "при запуске SoftPresenter",
   "Run": "Запустить",
   "Stays until taken off": "Пока не уберут",
   "Play This Playlist": "Воспроизвести этот список",
   "Muted": "Без звука",
   "Sound back on": "Включить звук",
   "Run this macro now": "Запустить этот макрос сейчас",
   "On stage": "На сцене",
   "Switch the audience screens off?": "Выключить экраны для зала?",
   "Switch the stage screens off?": "Выключить экраны для сцены?",
   "The congregation sees nothing on them until they are switched on again.": "Церковь ничего на них не увидит, пока их снова не включат.",
   "The people on the stage see nothing on them until they are switched on again.": "Те, кто на сцене, ничего на них не увидят, пока их снова не включат.",
   "Switch Off": "Выключить",
   "Look Up": "Найти",
   "Looked up": "Вы искали",
   "Look it up": "Найти",
   "A book, chapter and verse": "Книга, глава и стих",
   "Type a book, a chapter and a verse in any of the app’s languages, such as John 3:16 or Johannes 3,16. The verses come in the translations chosen at the computer.": "Введите книгу, главу и стих на любом из языков программы, например Иоанна 3:16 или John 3:16. Стихи показываются в переводах, выбранных на компьютере.",
   "Tap to show it": "Нажмите, чтобы показать",
   "In the Service": "В служении",
   "Open it in Service": "Открыть в Служении",
   "Next item": "Следующий пункт",
   "Looking…": "Поиск…",
   "Open Again": "Открыть снова",
   "Back": "Назад",
   "Next goes on through the chapter:": "«Далее» ведёт дальше по главе:",
   "Next:": "Далее:",
   "This is the end: Next changes nothing.": "Это конец: «Далее» ничего не меняет.",
   "Previous Track": "Предыдущий трек",
   "Next Track": "Следующий трек",
   "Announcements": "Объявления",
   "Type the Room’s Code": "Введите код зала",
   "Sign In with the Password": "Войти с паролем",
   "Try Again": "Повторить",
   "Another phone is running this room now": "Сейчас этим залом управляет другой телефон",
   "This phone was signed out when it joined. To run the room again, ask them to leave first: the room’s code comes back on its screen once nobody is running it.": "Когда он подключился, этот телефон был отключён. Чтобы снова управлять залом, сначала попросите того человека выйти: код зала вернётся на экран, когда залом никто не управляет.",
   "This phone was signed out of the room": "Этот телефон отключён от зала",
   "The room’s admin let the room go. Its code is on the room’s screen again.": "Администратор освободил зал. Код снова на экране зала.",
   "The room was let go": "Зал освобождён",
   "This phone was away for more than 10 minutes, so another phone could join with the room’s code.": "Этого телефона не было на связи больше 10 минут, поэтому другой телефон мог подключиться по коду зала.",
   "You left the room": "Вы вышли из зала",
   "To come back, use the code on the room’s screen.": "Чтобы вернуться, используйте код на экране зала.",
   "This phone isn’t running the room any more": "Этот телефон больше не управляет залом",
   "To run it again, use the code on the room’s screen.": "Чтобы снова управлять им, используйте код на экране зала.",
   "The main desk has this room": "Этим залом управляет главный компьютер",
   "You can watch. The keys come back when the desk lets go.": "Вы можете смотреть. Кнопки вернутся, когда главный компьютер освободит зал.",
   "Room": "Зал",
   "This device is running this room’s screens. Settings, and deleting what is kept on the box, need the password.": "Это устройство управляет экранами этого зала. Для настроек и удаления того, что хранится на устройстве зала, нужен пароль.",
   "Leave This Room": "Выйти из этого зала",
   "This device stops running the room, and the room’s code comes back on its screen": "Это устройство перестанет управлять залом, и код зала вернётся на экран",
   "For the room’s admin: everything, with settings": "Для администратора зала: всё, включая настройки",
   "Something is on the screen": "На экране что-то показывается",
   "Nobody can join this room while something is showing. If you leave now, the screen stays as it is until an admin clears it.": "Никто не может подключиться к этому залу, пока на экране что-то есть. Если выйти сейчас, экран останется как есть, пока администратор его не очистит.",
   "Clear All and Leave": "Очистить всё и выйти",
   "This phone couldn’t leave the room. Try again.": "Телефону не удалось выйти из зала. Попробуйте ещё раз.",
   "SoftPresenter said no.": "SoftPresenter отклонил это.",
   "Back to Settings": "Назад к настройкам",
   "Canva Sync": "Canva Sync",
   "The main computer keeps the screens. To run the room again, use the room’s code once it is back on the screen.": "Экранами управляет главный компьютер. Чтобы снова управлять залом, используйте код зала, когда он вернётся на экран.",
   "The file sent to this computer is deleted too. This can’t be undone.": "Файл, отправленный на этот компьютер, тоже удаляется. Это нельзя отменить.",
   "The file stays where it is on the computer. This can’t be undone.": "Файл останется на компьютере там, где лежит. Это нельзя отменить.",
   "A camera or computer sending over NDI shows here as soon as it is there.": "Камера или компьютер, передающий по NDI, появится здесь, как только станет доступен.",
   "NDI isn’t installed, so cameras and computers on the network don’t show here.": "NDI не установлен, поэтому камеры и компьютеры в сети здесь не показываются.",
   "Not sending": "Нет передачи",
   "No signal": "Нет сигнала",
   "NDI not installed": "NDI не установлен",
   "Looking for video inputs…": "Поиск видеовходов…",
   "No video inputs yet": "Видеовходов пока нет",
   "Still looking on the network…": "Поиск в сети ещё идёт…",
   "New inputs show here by themselves": "Новые входы появляются здесь сами",
   "Install NDI…": "Установить NDI…",
   "Already in the strip": "Уже в ленте медиа",
   "What the screens say. {Clock} is the time; {Timer: Name} is a timer.": "Что показывают экраны. {Clock} — время; {Timer: Name} — таймер.",
   "There is no such timer": "Такого таймера нет",
   "It has a picture now": "Сейчас изображение есть",
   "Video input": "Видеовход",
   "Waiting for a picture": "Ожидание изображения",
   "No picture": "Нет изображения",
   "Waiting": "Ожидание",
   "No picture now": "Сейчас изображения нет",
   "iPhone, iPad or Mac screen": "Экран iPhone, iPad или Mac",
   "AirPlay is off": "AirPlay выключен",
   "An AirPlay box is on the screens now, so its picture will show at once, with its sound if the box has Sound on.": "На экранах сейчас есть блок AirPlay, поэтому изображение появится сразу, а если в блоке включён звук, будет слышен и он.",
   "Waiting for a device": "Ждём устройство",
   "AirPlay is switched off": "AirPlay выключен",
   "The main computer is in control of this room.": "Этим залом управляет главный компьютер.",
   "AT THE END": "В КОНЦЕ",
   "STARTS AT": "НАЧАЛО",
   "ENDS AT": "КОНЕЦ",
   "STOP": "СТОП",
   "LOOP": "ПО КРУГУ",
   "NEXT": "ДАЛЕЕ",
   "Drag it into a playlist": "Перетащите в список",
   "Import songs or slides": "Импорт песен или слайдов",
   "Show a message": "Показать сообщение",
   "Song libraries": "Библиотеки песен",
   "The car with the lights on, please": "Чья машина с включёнными фарами?",
   "This sample only has": "В этом примере есть только",
   "Unmute": "Включить звук",
   "VoxLive": "VoxLive",
   "Words once…": "Слова один раз…",
   "Books": "Книги",
   "History": "История",
   "Page": "Страница",
   "Book": "Книга",
   "Old Testament": "Ветхий Завет",
   "New Testament": "Новый Завет",
   "Ch": "Гл.",
   "chapter": "глава",
   "· ⇧ for a passage": "· ⇧ для отрывка",
   "Passages that were on screen are listed here, newest first.": "Здесь появятся отрывки, которые были на экране, сначала новые.",
   "John 3:16 · Пс 22 · or words": "Ин 3:16 · Пс 22 · или слова",
   "Lists": "Списки",
   "Right-click for another playlist": "Другой список — правой кнопкой мыши",
   "Look up a passage and press Show to put it on screen.": "Найдите отрывок и нажмите «Показать», чтобы вывести его на экран.",
   "Tap a verse to show it.": "Коснитесь стиха, чтобы показать его.",
   "Tap a verse, then tap it again to show it.": "Коснитесь стиха, затем ещё раз, чтобы показать его.",
   "Look up a passage, then click a verse to put it on screen.": "Найдите отрывок и щёлкните стих, чтобы вывести его на экран.",
   "Look up a passage, then click a verse twice to put it on screen.": "Найдите отрывок и щёлкните стих дважды, чтобы вывести его на экран.",
   "Click a verse to put it on screen. Space and the arrows go on through the chapter.": "Нажмите на стих, чтобы вывести его на экран. Пробел и стрелки ведут дальше по главе.",
   "Click a verse to pick it; click it again to put it on screen. Space and the arrows go on through the chapter.": "Щёлкните стих, чтобы выбрать его; ещё один щелчок по нему выводит его на экран. Пробел и стрелки ведут дальше по главе.",
   "A double-click puts a slide on screen. Within the item already on screen, one click does; on the Bible page it always takes two.": "Двойной щелчок выводит слайд на экран. В пункте, который уже на экране, хватает одного щелчка; на странице Библии всегда нужны два.",
   "As in SoftProjector. Within the item already on screen, one click still shows; on the Bible page it always takes two.": "Как в SoftProjector. В пункте, который уже на экране, по-прежнему хватает одного щелчка; на странице Библии всегда нужны два.",
   "Enter puts up the verse with the ring; Space does too while nothing is on screen.": "Enter выводит стих в рамке; пробел тоже, пока на экране ничего нет.",
   "Puts this verse on the screens. Where slides go up with a double-click, the first click rings it and the next puts it up.": "Выводит этот стих на экраны. Если слайды показываются двойным щелчком, первый щелчок обводит стих рамкой, а следующий выводит его.",
   "SoftPresenter is older than this page. Load the page again.": "SoftPresenter старше этой страницы. Загрузите страницу заново.",
   "This passage reads differently now, so it wasn’t added. Check it, then add it again.": "Этот отрывок теперь читается иначе, поэтому не добавлен. Проверьте его и добавьте снова.",
   "Verse": {
    "in": [
     [
      ".br-verses",
      "Стих"
     ],
     [
      ".bkl-nums",
      "Стих"
     ]
    ],
    "else": "Verse"
   },
   "New Playlist…": "Новый список…",
   "Add to New Playlist…": "Добавить в новый список…",
   "Name": "Название",
   "Remove": "Убрать",
   "Delete Playlist": "Удалить список",
   "Create": "Создать",
   "New Song": "Новая песня",
   "New Slides": "Новые слайды",
   "Start with": "С чего начать",
   "Blank slides": "Пустые слайды",
   "Main Theme": "Основная тема",
   "Loop to First Slide": "По кругу к первому слайду",
   "CCLI song number": "Номер песни CCLI",
   "Usual": "Обычный",
   "New audio playlist": "Новый аудиосписок",
   "In this playlist": "В этом списке",
   "Start from words you type or paste.": "Начать со слов, которые вы введёте или вставите.",
   "Start with one empty slide.": "Начать с одного пустого слайда.",
   "The song’s words, if you have them: a blank line starts a new slide.": "Слова песни, если они у вас есть: пустая строка начинает новый слайд.",
   "A line in square brackets starts a group; a blank line starts a new slide; -- before a line starts its translation.": "Строка в квадратных скобках начинает часть; пустая строка начинает новый слайд; -- перед строкой начинает её перевод.",
   "It starts with one slide. Add more, and what goes on them, in the Edit view.": "Сначала в ней один слайд. Добавить слайды и то, что на них будет, можно в режиме «Правка».",
   "Who wrote the song, for its copyright line.": "Кто написал песню: для строки об авторских правах.",
   "The song’s number in the CCLI catalogue, for its copyright line.": "Номер песни в каталоге CCLI: для строки об авторских правах.",
   "New header": "Новый заголовок",
   "New placeholder": "Новое пустое место",
   "What it keeps a place for": "Для чего оставлено место",
   "OK": "OK",
   "Rename playlist": "Переименовать список",
   "The songs theme": "Тема песен",
   "Choose a song": "Выбрать песню",
   "No songs match": "Нет подходящих песен",
   "Its songs stay in the library.": "Его песни останутся в библиотеке.",
   "Move up": "Переместить вверх",
   "Move down": "Переместить вниз",
   "Nothing in this service yet.": "В этом служении пока ничего нет.",
   "An empty slide to lay out yourself": "Пустой слайд, который вы оформите сами",
   "Type or paste the words. They are split into slides and parts": "Введите слова или вставьте их. Они делятся на слайды и части",
   "Its name in the library.": "Название в библиотеке.",
   "The theme its slides are drawn with.": "Тема, в которой будут показываться слайды.",
   "Make it and open its slides.": "Создать и открыть слайды.",
   "Worship": {
    "in": [
     [
      "#askVal",
      "Прославление"
     ]
    ],
    "else": "Worship"
   },
   "Sermon slides": {
    "in": [
     [
      "#askVal",
      "Слайды проповеди"
     ]
    ],
    "else": "Sermon slides"
   },
   "Sunday Morning": {
    "in": [
     [
      "#askVal",
      "Воскресенье утром"
     ]
    ],
    "else": "Sunday Morning"
   },
   "Sunday Evening": {
    "in": [
     [
      "#askVal",
      "Воскресенье вечером"
     ]
    ],
    "else": "Sunday Evening"
   },
   "Changing songs, libraries and settings is done at the computer for now. Running the show and arranging playlists work from here.": "Песни, библиотеки и настройки пока меняются за компьютером. Вести показ и составлять списки можно отсюда.",
   "It is open now, so another playlist opens in its place.": "Сейчас он открыт, поэтому вместо него откроется другой список.",
   "That changed since this page last showed it. Look again, then try.": "С тех пор, как страница показала эти данные, они изменились. Посмотрите ещё раз и попробуйте снова.",
   "Undo at the computer puts this back.": "Вернуть можно командой «Отменить» на компьютере.",
   "The usual look": "Обычный вид",
   "Up": {
    "in": [
     [
      ".ph-ed-row",
      "Вверх"
     ]
    ],
    "else": "Up"
   },
   "Down": {
    "in": [
     [
      ".ph-ed-row",
      "Вниз"
     ]
    ],
    "else": "Down"
   },
   "Keep It Until Switched Back": "Оставить до возврата",
   "Show the screens in": "Показывать экраны в варианте",
   "Pick a song on the left to see its slides.": "Выберите песню слева, чтобы увидеть её слайды.",
   "Place in the video": "Место в видео",
   "None": "Ничего",
   "Change": "Сменить",
   "Turn Off": "Выключить",
   "Turn On": "Включить",
   "On": "Вкл",
   "After this song": "После этой песни",
   "After this": "После этого",
   "Start Over": "С начала",
   "Paused": "На паузе",
   "Find a song": "Найти песню",
   "on screen": "на экране",
   "All messages": "Все сообщения",
   "All timers": "Все таймеры",
   "Sound On": "Включить звук",
   "Sound Off": "Выключить звук",
   "Add": "Добавить",
   "Show All": "Показать всё",
   "Show the slide as after its last step": "Показать слайд как после последнего шага"
  },
  "patterns": [
   {
    "re": "^Waiting for a picture from (.+)$",
    "to": "Ожидание изображения от {1}",
    "key": "page.input_waiting"
   },
   {
    "re": "^(\\d*(?:[05-9]|1[1-4])) steps$",
    "to": "{1} шагов",
    "key": "slides.tag.steps"
   },
   {
    "re": "^((?:\\d*[02-9])?[2-4]) steps$",
    "to": "{1} шага",
    "key": "slides.tag.steps"
   },
   {
    "re": "^((?:\\d*[02-9])?1) steps$",
    "to": "{1} шаг",
    "key": "slides.tag.steps"
   },
   {
    "re": "^No picture from (.+)$",
    "to": "Нет изображения от {1}",
    "key": "page.input_none"
   },
   {
    "re": "^macOS kept SoftPresenter from reading these saved sign-ins: (.+?)\\. Nothing is lost\\. Press Try Again, and when macOS asks, choose Always Allow and type this Mac’s password\\. It asks once for each\\.$",
    "to": "macOS не дала SoftPresenter прочитать сохранённые входы: {1}. Ничего не потеряно. Нажмите «Повторить» и, когда macOS спросит, выберите «Разрешать всегда» и введите пароль этого Mac. Она спросит по одному разу для каждого.",
    "key": "notices.keychain.denied_many"
   },
   {
    "re": "^macOS kept SoftPresenter from reading the saved sign-in for (.+?)\\. Nothing is lost\\. Press Try Again, and when macOS asks, choose Always Allow and type this Mac’s password\\.$",
    "to": "macOS не дала SoftPresenter прочитать сохранённый вход для {1}. Ничего не потеряно. Нажмите «Повторить» и, когда macOS спросит, выберите «Разрешать всегда» и введите пароль этого Mac.",
    "key": "notices.keychain.denied_one"
   },
   {
    "re": "^Nothing was found for “(.+)”\\. Type a book, a chapter and a verse\\.$",
    "to": "По запросу «{1}» ничего не найдено. Введите книгу, главу и стих.",
    "key": "page.bible.nothing"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then the next item$",
    "to": "{1} · затем следующий пункт",
    "key": "page.media.long_next"
   },
   {
    "re": "^(.+) \\(⌥(\\d), then 1 to 9 for what is in it\\)$",
    "to": "{1t} (⌥{2}, затем 1 … 9 внутри вкладки)",
    "key": "page.tool_tab.hint"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then clears$",
    "to": "{1} · затем уберётся",
    "key": "page.media.long_clears"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then stops$",
    "to": "{1} · затем остановится",
    "key": "page.media.long_stops"
   },
   {
    "re": "^(\\d+) items · click to play them round$",
    "to": "Пунктов: {1} · нажмите, чтобы пустить по кругу",
    "key": "page.slides.click_to_play"
   },
   {
    "re": "^(\\d+) items · tap to play them round$",
    "to": "Пунктов: {1} · нажмите, чтобы пустить по кругу",
    "key": "page.slides.tap_to_play"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · loops$",
    "to": "{1} · по кругу",
    "key": "page.media.long_loops"
   },
   {
    "re": "^Delete (.+?) from the media bin\\?$",
    "to": "Удалить {1} из медиатеки?",
    "key": "dialogs.delete_media"
   },
   {
    "re": "^Running SoftPresenter as (.+)$",
    "to": "Вы управляете SoftPresenter с устройства {1}",
    "key": "page.conn.as"
   },
   {
    "re": "^leaves after (\\d+(?:\\.\\d+)?)s$",
    "to": "уберётся через {1} с",
    "key": "page.message.leaves_after"
   },
   {
    "re": "^Clears itself after (\\d+)s$",
    "to": "Уберётся само через {1} с",
    "key": "page.prop.clears_after"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long$",
    "to": "Длительность {1}",
    "key": "page.media.long"
   },
   {
    "re": "^Add to “(.+)” as a Slide$",
    "to": "Добавить в «{1}» как слайд",
    "key": "page.media.add_as_slide"
   },
   {
    "re": "^Notices: (\\d+) need you$",
    "to": "Уведомлений, ждущих вас: {1}",
    "key": "page.notices.many"
   },
   {
    "re": "^(.+), (\\d+(?:\\.\\d+)?) s$",
    "to": "{1t}, {2} с",
    "key": "page.transition.comma_time"
   },
   {
    "re": "^Counts down from (.+?)$",
    "to": "Обратный отсчёт от {1}",
    "key": "tools.timer.down_from"
   },
   {
    "re": "^Add to Playlist “(.+)”$",
    "to": "Добавить в список «{1}»",
    "key": "page.media.add_to_playlist"
   },
   {
    "re": "^(.+) (\\d+(?:\\.\\d+)?)s$",
    "to": "{1t} {2} с",
    "key": "page.transition.time"
   },
   {
    "re": "^Notices: 1 needs you$",
    "to": "Уведомления: 1 ждёт вас",
    "key": "page.notices.one"
   },
   {
    "re": "^CCLI Licence # (.+)$",
    "to": "Лицензия CCLI № {1}",
    "key": "page.song.ccli"
   },
   {
    "re": "^Step (.+?) of (.+?)$",
    "to": "Шаг {1} из {2}",
    "key": "right.preview.build"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?) s$",
    "to": "{1} с",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?)s$",
    "to": "{1} с",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(.+?) libraries$",
    "to": "{1} библиотеках",
    "key": "setup.ready.libraries"
   },
   {
    "re": "^(.+) · details$",
    "to": "{1} · сведения",
    "key": "page.song.details"
   },
   {
    "re": "^(\\d+) of (\\d+)$",
    "to": "{1} из {2}",
    "key": "slides.tag.step_of"
   },
   {
    "re": "^Bible · (.+)$",
    "to": "Библия · {1}",
    "key": "page.find.bible_tag"
   },
   {
    "re": "^Add to (.+?)$",
    "to": "Добавить в «{1}»",
    "key": "left.song.add_to"
   },
   {
    "re": "^(.+?) tracks$",
    "to": "{1} трека",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^(.+?) slides$",
    "to": "{1} слайда",
    "key": "edit.slides.dragged"
   },
   {
    "re": "^Song · (.+)$",
    "to": "Песня · {1}",
    "key": "find.tag.song_group"
   },
   {
    "re": "^(.+?) items$",
    "to": "{1} пункта",
    "key": "media.items"
   },
   {
    "re": "^(.+?) songs$",
    "to": "{1} песни",
    "key": "integrations.songbooks.songs"
   },
   {
    "re": "^(.+?) track$",
    "to": "{1} трек",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Start (.+?)$",
    "to": "Запустить: {1}",
    "key": "tools.steps.timer_start"
   },
   {
    "re": "^(\\d+) steps$",
    "to": "Шагов: {1}",
    "key": "page.macro.steps"
   },
   {
    "re": "^(.+?) verse$",
    "to": "{1} стих",
    "key": "biblepage.found.verses"
   },
   {
    "re": "^(\\d+) verses$",
    "to": "Стихов: {1}",
    "key": "biblepage.found.verses"
   },
   {
    "re": "^(.+?) video$",
    "to": "{1} видео",
    "key": "notices.pack.videos_plain"
   },
   {
    "re": "^Delete “(.+)”\\?$",
    "to": "Удалить «{1}»?",
    "key": "page.playlist.delete_ask"
   },
   {
    "re": "^Remove (\\d+) Items from Playlist$",
    "to": "Убрать из списка ({1})",
    "key": "left.item.remove_many"
   },
   {
    "re": "^Move (\\d+) Up$",
    "to": "Переместить вверх ({1})",
    "key": "left.item.move_up_many"
   },
   {
    "re": "^Move (\\d+) Down$",
    "to": "Переместить вниз ({1})",
    "key": "left.item.move_down_many"
   },
   {
    "re": "^Another playlist has the same name\\. This one is number (\\d+) in the list; items in it: (\\d+)\\.$",
    "to": "Есть ещё один список с таким названием. Этот — номер {1} по порядку; пунктов в нём: {2}.",
    "key": "page.playlist.which_of_two"
   },
   {
    "re": "^1 step$",
    "to": "1 шаг",
    "key": "slides.tag.steps"
   }
  ],
  "keys": {
   "Shift": "Shift"
  },
  "format": {
   "decimal": ",",
   "group": " ",
   "group_from": 4,
   "quote_open": "«",
   "quote_close": "»"
  }
 },
 "uk": {
  "exact": {
   "+1 s": "+1 С",
   "+10 s": "+10 С",
   "−1 s": "−1 С",
   "−10 s": "−10 С",
   "1 song": "1 пісня",
   "A Bible passage…": "Уривок з Біблії…",
   "A header…": "Заголовок…",
   "A Library Folder…": "Папка бібліотеки…",
   "A media playlist": "Медіасписок",
   "A note for the people on stage": "Нотатка для тих, хто на сцені",
   "A picture": "Зображення",
   "A picture or video": "Зображення або відео",
   "A placeholder…": "Порожнє місце…",
   "A playlist is the running order of a service: songs, Bible passages, pictures and videos, in the order they come.": "Список — це порядок служіння: пісні, уривки з Біблії, зображення й відео в тому порядку, в якому вони йдуть.",
   "A question is waiting: click to answer it": "Чекає запитання: клацніть, щоб відповісти",
   "a service, in order": "служіння, за порядком",
   "A small tag beside each button with its key. Also in Settings › Keys.": "Маленька мітка з клавішею біля кожної кнопки. Також у розділі Налаштування › Клавіші.",
   "A Song Bundle…": "Пакет пісень…",
   "A song…": "Пісня…",
   "A Table": "Таблиця",
   "A video": "Відео",
   "A video that plays again from its start": "Відео, яке грає знову з початку",
   "A–Z": "А–Я",
   "Actions": "Дії",
   "Add a Bible passage": "Додати уривок з Біблії",
   "Add a header": "Додати заголовок",
   "Add a live video input: a camera or computer sending over NDI, or an iPhone, iPad or Mac screen": "Додати відеовхід для показу наживо: камеру чи компʼютер, що передає через NDI, або екран iPhone, iPad чи Mac",
   "Add a song": "Додати пісню",
   "Add a track to this playlist": "Додайте трек до цього списку",
   "Add a video input": "Додати відеовхід",
   "Add Media": "Додати медіа",
   "Add pictures or videos": "Додати зображення або відео",
   "Add pictures or videos from this computer": "Додати зображення або відео з цього компʼютера",
   "Add pictures or videos to show behind the words": "Додайте зображення або відео, щоб показувати їх за словами",
   "Add Slide": "Додати слайд",
   "Add songs": "Додати пісні",
   "Add the Sample Backgrounds": "Додати зразки фонів",
   "Add to playlist": "Додати до списку",
   "Add to Playlist": "Додати до списку",
   "Add tracks": "Додати треки",
   "Add Video Input": "Додати вхід",
   "Adding music is done at the computer for now.": "Додавати музику поки що можна за компʼютером.",
   "Adding pictures and videos from here comes with the next step. Add them at the computer for now.": "Додавати зображення й відео звідси можна буде на наступному етапі. Поки що додавайте їх за компʼютером.",
   "Advanced": {
    "in": [
     [
      ".st-navg",
      "Додатково"
     ]
    ],
    "else": "Більше"
   },
   "All Media": "Усі медіа",
   "All slides": "Усі слайди",
   "All verses": "Усі вірші",
   "All Songs": "Усі пісні",
   "Also on screen:": "Також на екрані:",
   "An empty place": "Порожнє місце",
   "Announce": "Оголошення",
   "Another…": "Інший…",
   "Arrangement": "Порядок виконання: співати частини пісні в іншому порядку",
   "Artist": "Виконавець",
   "As listed": "Як є",
   "At the end": "У кінці",
   "At the end of a song, Next": "Наприкінці пісні кнопка «Далі»",
   "Audience": "Зал",
   "Audience screens on or off (⇧⌘1)": "Екрани для залу: увімкнути або вимкнути (⇧⌘1)",
   "Audience screens, stage screens, on or off": "Екрани для залу, екрани для сцени: увімкнути чи вимкнути",
   "Audio": "Аудіо",
   "Audio playlist": "аудіосписок",
   "Author": "Автор",
   "Back 15 seconds": "Назад на 15 секунд",
   "Back to Screen": "Назад до екрана",
   "Back to Service": "Назад до служіння",
   "Back to where the video starts": "Повернутися туди, де відео починається",
   "Bible": "Біблія",
   "Bible, too (Bold while editing a slide)": "Також Біблія (жирний шрифт під час редагування слайда)",
   "Bibles": "Біблії",
   "Blinds": "Жалюзі",
   "Built in": "Вбудована",
   "Built-in": "Вбудована",
   "Cancel": "Скасувати",
   "CCLI Song #": "№ пісні в CCLI",
   "Change it": "Змінити",
   "Changing things": "Зміни",
   "Checkerboard": "Шахівниця",
   "Choose": "Вибрати",
   "Choose a library or playlist (⌘P)": "Вибрати список або бібліотеку (⌘P)",
   "Choose a song…": "Вибрати пісню…",
   "Choose which media the strip shows": "Виберіть, які медіа показувати на смузі",
   "Choosing from the menu bar is done at the computer, not from the remote page.": "Вибирати в смузі меню можна за компʼютером, не зі сторінки пульта.",
   "Choosing the stage layouts": "Вибір макетів сцени",
   "Chorus": "Приспів",
   "Clear": {
    "in": [
     [
      ".vd",
      "ЗНЯТИ"
     ]
    ],
    "else": "Прибрати"
   },
   "CLEAR": {
    "in": [
     [
      ".video-points",
      "ПРИБРАТИ"
     ]
    ],
    "else": "ЧИСТО"
   },
   "Clear All": "Очистити все",
   "Clear everything": "Очистити все",
   "Clear from the screen": "Прибрати з екрана",
   "Clear it": "Прибрати",
   "Clear the slide, media, props, audio or messages: the layer keys under the preview": "Прибрати слайд, медіа, накладки, аудіо чи повідомлення: клавіші шарів під попереднім переглядом",
   "Clearing": "Очищення",
   "Click to show it": "Клацніть, щоб показати",
   "Clock": "Годинник",
   "Close": "Закрити",
   "Colour bars": "Смуги",
   "comes to the remote page with the next step. Use the computer for now.": "зʼявиться на сторінці пульта на наступному етапі. Поки що користуйтеся компʼютером.",
   "Connect": "Підключити",
   "Connect Again": "Підключитися знову",
   "Connected": "Підключено",
   "Connecting…": "Підключення…",
   "Continuous": "Підряд",
   "Controls": "Керування",
   "Copy": "Скопіювати",
   "Copy Style": "Скопіювати стиль",
   "Copy, cut, paste the picked slides (objects in Edit)": "Скопіювати, вирізати, вставити вибрані слайди (обʼєкти в Редакторі)",
   "Could not sign in.": "Не вдалося увійти.",
   "Crossfade": "Перехід",
   "Cut": {
    "in": [
     [
      "#foot",
      "Одразу"
     ]
    ],
    "else": "Вирізати"
   },
   "Delete": {
    "in": [
     [
      ".ui-keys",
      "Delete"
     ]
    ],
    "else": "Видалити"
   },
   "Delete Song from Library…": "Видалити пісню з бібліотеки…",
   "Delete what is picked: what Undo brings back goes at once (playlist items, slides, a media playlist’s items); songs in a library, pictures in the bin and screens ask first": "Видалити вибране: те, що повертає «Відмінити», видаляється одразу (пункти списку, слайди, пункти медіасписку); пісні в бібліотеці, зображення в медіатеці та екрани спершу питають",
   "Delete…": "Видалити…",
   "Details": "Відомості: автор, видавець і номер CCLI пісні",
   "Disable": "Вимкнути слайд",
   "Disconnected at the computer: click to connect again": "Відключено на компʼютері: клацніть, щоб підключитися знову",
   "Disconnected at the computer.": "Відключено на компʼютері.",
   "Dissolve": "Плавно",
   "Done": "Готово",
   "Door": "Двері",
   "Drag it into a playlist or a library": "Перетягніть у список або в бібліотеку",
   "Drag to give the media more rows, or fewer": "Потягніть, щоб дати медіа більше рядів або менше",
   "Duplicate": "Дублювати",
   "Edit": {
    "in": [
     [
      "#modes",
      "Редактор"
     ]
    ],
    "else": "Редагувати"
   },
   "Edit this slide": "Редагувати цей слайд",
   "Edit Words": "Редагувати слова",
   "End here": "Кінець тут",
   "End the video where it is now, every time": "Закінчувати відео на цьому місці щоразу",
   "Ends at": "Кінець",
   "English": "англійською",
   "Every other transition": "Усі інші переходи і їхня тривалість",
   "every song you keep": "усі ваші пісні",
   "Exporting is done at the computer for now.": "Експортувати поки що можна за компʼютером.",
   "Fade": "Згасання",
   "Fade Black": "Згасання в чорне",
   "Fade White": "Згасання в біле",
   "File": {
    "in": [
     [
      ".vd",
      "ФАЙЛ"
     ]
    ],
    "else": "Файл"
   },
   "Fill with Song…": "Заповнити піснею…",
   "Filter": "Фільтр",
   "Find a song, a line or a verse": "Знайти пісню, рядок або вірш",
   "Find a song, a line, or a verse": "Знайти пісню, рядок або вірш",
   "Find a Song": "Знайти пісню",
   "First slide of the song, or verse in Bible": "Перший слайд пісні або перший вірш у Біблії",
   "Flip": "Перевертання",
   "Fly In": "Виліт",
   "Folders become libraries": "Папки стають бібліотеками",
   "Forward 15 seconds": "Уперед на 15 секунд",
   "Free songbooks are added at the computer for now.": "Безкоштовні збірники поки що додають за компʼютером.",
   "Free Songbooks…": "Безкоштовні збірники…",
   "Go to Next": "Перейти далі",
   "Go to the next item": "Перейти до наступного елемента",
   "Go to the slide on screen": "Перейти до слайда, що на екрані",
   "Goes On to the Next Song": "Переходить до наступної пісні",
   "Going places": "Переходи",
   "Gone": {
    "in": [
     [
      ".vd",
      "МИНУЛО"
     ]
    ],
    "else": "Немає"
   },
   "Grid": "Сітка",
   "Group": "Частина",
   "Hide": "Сховати",
   "Hide the media strip": "Сховати смугу медіа",
   "Hot Key…": "Гаряча клавіша…",
   "How slides and media go on screen": "Як слайди й медіа зʼявляються на екрані",
   "How the slides are drawn here": "Як тут виглядають слайди",
   "Import Folder…": "Імпортувати папку…",
   "Import Songs": "Імпортувати пісні",
   "Import…": "Імпортувати…",
   "Importing a folder of songs is done at the computer for now.": "Папку з піснями поки що імпортують за компʼютером.",
   "In Edit: a new text box, duplicate, pick everything": "У Редакторі: нове текстове поле, дублювати, вибрати все",
   "In Edit: nudge the picked object (Shift for one pixel)": "У Редакторі: зсунути вибраний обʼєкт (із Shift — на один піксель)",
   "Install": "Встановити",
   "Install from File…": "Встановити з файлу…",
   "Iris": "Діафрагма",
   "is empty": "— порожній список",
   "Jump": "Перемотка",
   "Jump to a group (C for the chorus), or a slide’s own hot key": "Перейти до частини (C — приспів) або за власною гарячою клавішею слайда",
   "Keep playing until stopped: after the last track, start again from the first (with Play through off, play this track again)": "Грати, доки не зупините: після останнього треку почати знову з першого (коли «Підряд» вимкнено, повторювати цей трек)",
   "Keys": "Клавіші",
   "Label": "Мітка",
   "Languages": "Мови",
   "Large": "Великий",
   "Last slide of the song, or verse in Bible": "Останній слайд пісні або останній вірш у Біблії",
   "Layout": "Макет",
   "Length": "Тривалість",
   "Library": "Бібліотека",
   "List": "Список",
   "Longest": "Найдовші",
   "Look a passage up, then Add to playlist": "Знайдіть уривок, потім натисніть «Додати до списку»",
   "Looking up the Bible comes to the remote page with the next step. Use the Bible page at the computer for now.": "Пошук у Біблії зʼявиться на сторінці пульта на наступному етапі. Поки що користуйтеся сторінкою Біблії на компʼютері.",
   "Loop": {
    "in": [
     [
      ".lv-audio",
      "По колу"
     ]
    ],
    "else": "По колу"
   },
   "Loops": {
    "in": [
     [
      ".vd, .vd-handle",
      "По колу"
     ]
    ],
    "else": "По колу"
   },
   "Lower third": "Нижня третина",
   "Macros": "Макроси",
   "Main": "Основна",
   "Media": "Медіа",
   "Media goes on with": "Перехід для медіа",
   "Media Playlists": "Медіасписки",
   "Medium": "Середній",
   "Menus and windows": "Меню і вікна",
   "Message": "Повідомлення",
   "Messages": "Повідомлення",
   "More": "Більше",
   "Move": "Переміщення",
   "Move Down": "Перемістити нижче",
   "Move Earlier": "Раніше",
   "Move In": "Насування",
   "Move Later": "Пізніше",
   "Move Up": "Перемістити вище",
   "Mute": "Вимкнути звук",
   "New": {
    "in": [
     [
      ".sh-add",
      "Створити"
     ],
     [
      "[data-a=\"newPlaylist\"]",
      "Новий"
     ]
    ],
    "else": "Новий таймер"
   },
   "New library": "Нова бібліотека",
   "New Media Playlist…": "Новий медіасписок…",
   "New playlist": "Новий список",
   "New Song or New Slides: from words, blank slides or files": "Нова пісня або слайди: з тексту, порожніх слайдів або файлів",
   "New song": "Нова пісня",
   "Next": "Далі",
   "Next at the end of a song goes on to the next song": "«Далі» в кінці пісні переходить до наступної пісні",
   "Next slide": "Наступний слайд",
   "Next track": "Наступний трек",
   "No macros yet": "Макросів ще немає",
   "No media is on screen": "На екрані немає медіа",
   "No pictures or videos yet": "Зображень і відео ще немає",
   "No props yet": "Накладок ще немає",
   "No song is open": "Жодну пісню не відкрито",
   "No songs here yet. Make one, import some, or drag songs onto this library’s name.": "Тут ще немає пісень. Створіть пісню, імпортуйте кілька або перетягніть пісні на назву цієї бібліотеки.",
   "No timers yet": "Таймерів ще немає",
   "No tracks yet. Add music files from this computer.": "Треків ще немає. Додайте музичні файли з цього компʼютера.",
   "Not connected to SoftPresenter. Trying again…": "Немає звʼязку з SoftPresenter. Пробуємо знову…",
   "Notes": "Нотатки",
   "Nothing": "Нічого",
   "Nothing found": "Нічого не знайдено",
   "Nothing on screen": "На екрані нічого немає",
   "Nothing showing": "Нічого не показується",
   "Nothing to play": "Немає що грати",
   "Nothing to redo": "Нічого повторювати",
   "Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.": "Поки нічого. Сюди приходять проблеми, запитання і те, що стається поза увагою (додано до іншого списку, файл прочитано чи записано).",
   "Nothing to undo": "Нічого відміняти",
   "Notices": "Сповіщення",
   "Notices: A question is waiting: click to answer it": "Сповіщення: запитання чекає на відповідь — клацніть, щоб відповісти",
   "Notices: Something went wrong: click to see": "Сповіщення: щось пішло не так — клацніть, щоб переглянути",
   "Off": {
    "in": [
     [
      ".ui-sw",
      "Вимк"
     ],
     [
      "#outAudience, #outStage",
      "Вимк"
     ]
    ],
    "else": "Вимк"
   },
   "ON": "УВІМК",
   "On screen": "На екрані",
   "ON SCREEN": "НА ЕКРАНІ",
   "One language": "Одна мова",
   "Open": "Відкрити",
   "Open a group of choices; go back": "Відкрити набір варіантів; повернутися",
   "Open Timers, Messages, Props, Macros, Stage, Audio, VoxLive": "Відкрити Таймери, Повідомлення, Накладки, Макроси, Сцену, Аудіо, VoxLive",
   "Or use the sample backgrounds": "Або візьміть зразки фонів",
   "Order": "Порядок",
   "Other languages": "Інші мови",
   "Password": "Пароль",
   "Paste": "Вставити",
   "Paste Style": "Вставити стиль",
   "Pause": "Пауза",
   "Pick several in the left column: grow the pick, or pick them all": "Вибрати кілька в лівій колонці: розширити вибір або вибрати все",
   "Picture": "Зображення",
   "Pictures": "Зображення",
   "Placeholder": "Порожнє місце",
   "Play": "Відтворити",
   "Play on Announcements Layer": "Відтворити в шарі оголошень",
   "Play the tracks in a random order": "Відтворювати треки у випадковому порядку",
   "Play this track": "Відтворити цей трек",
   "Play through": "Підряд",
   "Playing": "Грає",
   "Playlist": "Список",
   "Playlists": "Списки",
   "Playlists and libraries": "Списки й бібліотеки",
   "Press / to search from anywhere": "Натисніть /, щоб шукати будь-звідки",
   "Prev": "Назад",
   "Previous": "Назад",
   "Previous slide": "Попередній слайд",
   "Previous track": "Попередній трек",
   "Props": "Накладки",
   "Public domain": "Суспільне надбання",
   "Publisher": "Видавець",
   "Push": "Виштовхування",
   "Put it on screen": "Показати на екрані",
   "Quick Help": "Швидка довідка",
   "Quick Help: switch it on, then point at anything to see what it does. For every key, press ?": "Швидка довідка: увімкніть її і наведіть вказівник на будь-що, щоб дізнатися, що це робить. Усі клавіші — натисніть ?",
   "Ready": "Готово",
   "Reconnecting…": "Перепідключення…",
   "Redo": "Повторити",
   "Remote": "Пульт",
   "Remote Control": "Дистанційне керування",
   "Remove from Playlist": "Вилучити зі списку",
   "Rename": "Перейменувати",
   "Reorder or Remove…": "Переставити або прибрати…",
   "Reset": "Скинути",
   "Reveal": "Відкриття",
   "Running the slides": "Ведення слайдів",
   "s": "с",
   "Save": "Зберегти",
   "Saved": "Збережені",
   "Scaling": "Масштаб",
   "Screen": "Екран",
   "Screens": "Екрани",
   "Service": "Служіння",
   "Service (⌥S)": "Служіння (⌥S)",
   "Service, Bible (ready for a reference), Edit (in the app ⌘1 ⌘2 ⌘3; a browser keeps those)": "Служіння, Біблія (готова до введення посилання), Редактор (у програмі ⌘1 ⌘2 ⌘3; у браузері вони зайняті)",
   "Settings": "Налаштування",
   "Settings are changed at the computer.": "Налаштування змінюють за компʼютером.",
   "Shared by churches": "Ними поділилися церкви",
   "Show": "Показати",
   "Show Media": "Показати медіа",
   "The Bible page at the computer has changed, so nothing was put on screen. Check the passage, then show it again.": "Сторінка Біблії на компʼютері змінилася, тому на екран нічого не виведено. Перевірте уривок і покажіть його ще раз.",
   "Show keys on buttons": "Клавіші на кнопках",
   "Show that picture or video": "Показати це зображення чи відео",
   "Show the slides as": "Показати слайди як",
   "Shuffle": "Вперемішку",
   "Sign In": "Увійти",
   "Sign Out": "Вийти",
   "Sign out of this device?": "Вийти на цьому пристрої?",
   "Sign Out of This Device…": "Вийти на цьому пристрої…",
   "Signing in…": "Вхід…",
   "Size": "Розмір",
   "Slide": "Слайд",
   "Slide size": "Розмір слайдів",
   "Slides": "Слайди",
   "Slides go on with": "Перехід для слайдів",
   "Slides…": "Слайди…",
   "Small": "Малий",
   "SoftPresenter forgets this device. Signing in again needs the password.": "SoftPresenter забуде цей пристрій. Щоб увійти знову, знадобиться пароль.",
   "SoftPresenter Remote Control": "Пульт SoftPresenter",
   "Something went wrong: click to see": "Щось пішло не так: клацніть, щоб побачити",
   "Song": "Пісня",
   "Song Files…": "Файли пісень…",
   "Sound": "Звук",
   "Split": "Розділення",
   "Stage": "Сцена",
   "Stage screens on or off (⇧⌘2)": "Екрани для сцени: увімкнути або вимкнути (⇧⌘2)",
   "Start": "Запустити",
   "Start again from the beginning": "Почати знову з початку",
   "Start here": "Початок тут",
   "Start or stop": "Запустити або зупинити",
   "Start that timer, show that message or prop, run that macro, switch the stage to that layout, play that track": "Запустити цей таймер, показати це повідомлення чи накладку, виконати цей макрос, перемкнути сцену на цей макет, відтворити цей трек",
   "Start the video from where it is now, every time": "Починати відео з цього місця щоразу",
   "Starts at": "Початок",
   "Stay on the last picture": "Лишитися на останньому кадрі",
   "Stays on the Last Slide": "Залишається на останньому слайді",
   "Stop": "Зупинити",
   "Swap": "Обмін",
   "Table": "Таблиця",
   "Take off": "Прибрати",
   "Take the video off the screen": "Прибрати відео з екрана",
   "Template": "Шаблон",
   "Test pattern:": "Тестове зображення:",
   "The backdrop is set at the computer for now: Settings › Screens.": "Заставку поки що вибирають за компʼютером: Налаштування › Екрани.",
   "The computer didn't answer.": "Компʼютер не відповів.",
   "The item above or below, picked at its first slide; in Bible, the verse before or after": "Пункт вище чи нижче; у Біблії — вибрати попередній чи наступний вірш",
   "The keys listed in Settings › Keys do what it says there. Any other key can be added.": "Клавіші зі списку Налаштування › Клавіші роблять те, що там указано. Можна додати будь-яку іншу клавішу.",
   "The live tools": "Під час служіння",
   "The menu for the slide on screen": "Меню слайда, що на екрані",
   "The picked slide or verse goes on screen (after a search, or ↑ ↓)": "Вибраний слайд або вірш виходить на екран (після пошуку або ↑ ↓)",
   "The sample backgrounds are added at the computer for now: the media bin’s list, Add the Sample Backgrounds.": "Зразки фонів поки що додають за компʼютером: у списку медіатеки, «Додати зразки фонів».",
   "The video's sound, on or off": "Звук відео: увімкнено чи вимкнено",
   "The video's volume": "Гучність відео",
   "The volume videos play at is set at the computer for now.": "Гучність відео поки що налаштовують за компʼютером.",
   "The whole video again": "Знову відео повністю",
   "Theme": "Тема",
   "then 1–9": "потім 1 … 9",
   "Then clears": "Потім зникне з екрана",
   "This device is remembered once it signs in, until it is forgotten in Settings › Phone remote on the computer.": "Цей пристрій запамʼятовується після входу, доки його не забудуть на компʼютері: Налаштування › Пульт на телефоні.",
   "This Device…": "Цей пристрій…",
   "This input’s sound, on or off": "Увімкнути чи вимкнути звук цього входу",
   "This library has no songs yet.": "У цій бібліотеці поки що немає пісень.",
   "This list": "Цей перелік (унизу є «Клавіші на кнопках»)",
   "This picture": "Це зображення",
   "Timers": "Таймери",
   "track": "Трек",
   "Transition": "Перехід",
   "Transitions": "Переходи",
   "Translation": "Переклад",
   "Two languages": "Дві мови",
   "Type a message for the screens": "Напишіть повідомлення для екранів",
   "Type the message first.": "Спочатку введіть повідомлення.",
   "Typing in a box: bold, italic, underlined, for the words selected (or the whole box)": "Під час введення в полі: жирний, курсив, підкреслений — для вибраних слів (або всього поля)",
   "Undo": "Відмінити",
   "Undo, redo": "Відмінити, повторити",
   "Use as Backdrop": "Зробити заставкою",
   "Use it in": "Використати в",
   "Verse 1": "Куплет 1",
   "Verse 2": "Куплет 2",
   "Video": "Відео",
   "Video inputs are added at the computer for now.": "Відеовходи поки що додають за компʼютером.",
   "View": "Вигляд",
   "Volume": "Гучність",
   "Waiting for SoftPresenter": "Чекаємо на SoftPresenter",
   "Waiting for SoftPresenter to answer. Try again in a moment.": "Чекаємо на відповідь SoftPresenter. Спробуйте ще раз за мить.",
   "When a track ends, go on to the next": "Коли трек закінчується, переходити до наступного",
   "Where in the track": "Місце в треку",
   "Where the message goes": "Куди йде повідомлення",
   "White": "Біле",
   "Wipe": "Шторка",
   "With nothing on screen, move the pick; Space or Page Down or Enter puts it on": "Коли на екрані порожньо, вибрати слайд; пробіл, Page Down або Enter виводить його на екран",
   "Words": {
    "in": [
     [
      ".ui-sheet",
      "Слова"
     ]
    ],
    "else": "Слова"
   },
   "Words from Text…": "Слова з тексту…",
   "Words only": "Лише слова",
   "Words Only": "Лише слова",
   "Year": "Рік",
   "Your languages": "Ваші мови",
   "Zoom In": "Наближення",
   "Letting a phone, iPad or Mac show its screen is decided at the computer, not from the remote page.": "Дозволити телефону, iPad чи Mac показувати свій екран можна лише за компʼютером, не зі сторінки пульта.",
   "There is no track to play. Add music at the computer.": "Немає треку для відтворення. Додайте музику за компʼютером.",
   "Not connected to SoftPresenter.": "Немає звʼязку з SoftPresenter.",
   "Find a song, a line of its words, or a Bible verse. Press / to start typing.": "Знайдіть пісню, рядок її тексту або вірш Біблії. Натисніть /, щоб почати введення.",
   "Open this item. Its slides show in the middle; nothing changes on screen.": "Відкрити цей пункт. Його слайди зʼявляться посередині; на екрані нічого не зміниться.",
   "More to do with this.": "Інші дії з цим.",
   "Type to show only the items whose names have these letters.": "Введіть літери, щоб показати лише назви, у яких вони є.",
   "Put this slide on screen.": "Показати цей слайд на екрані.",
   "Show this picture or video on the media layer, behind the words.": "Показати це зображення чи відео на шарі медіа, за словами.",
   "Choose what goes in this empty place in the playlist.": "Виберіть, що буде на цьому порожньому місці у списку.",
   "Change slides at once, with no fade.": "Слайди змінюються одразу, без переходу.",
   "Fade from one slide to the next.": "Плавний перехід від слайда до слайда.",
   "How large the slides are drawn here.": "Розмір слайдів у цьому вікні.",
   "Which screens this preview shows: the audience’s or the stage’s.": "Які екрани показує цей перегляд: зали чи сцени.",
   "Take everything off the screens.": "Прибрати все з екранів.",
   "Put this timer back to its full time.": "Повернути таймер до повного часу.",
   "Type words to show once, without keeping them as a message.": "Введіть текст, щоб показати його один раз, не зберігаючи як повідомлення.",
   "Show this message on the screens, or take it off.": "Показати це повідомлення на екранах або прибрати його.",
   "Choose which audio playlist plays.": "Виберіть, який аудіосписок грає.",
   "Move to another place in the track.": "Перейти до іншого місця треку.",
   "How loud the music plays.": "Гучність музики.",
   "How long one track fades into the next": "Скільки триває плавний перехід одного треку в наступний",
   "Add music to this audio playlist.": "Додати музику до цього аудіосписку.",
   "Show or hide the playlist.": "Показати або сховати список.",
   "Go back to the slide before.": "Повернутися до попереднього слайда.",
   "Go on to the next slide.": "Перейти до наступного слайда.",
   "At the End": "Наприкінці",
   "Band": "Смуга",
   "What the audience sees": "Що бачить зал",
   "1 item": "1 пункт",
   "No slide on screen": "На екрані немає слайда",
   "words hidden": "текст приховано",
   "more of this slide": "продовження слайда",
   "The end of this item": "Кінець цього пункту",
   "The end of the service": "Кінець служіння",
   "New Media Playlist": "Новий медіасписок",
   "This media playlist is empty. Add pictures or videos": "Цей медіасписок порожній. Додайте зображення або відео",
   "New notices": "Нові сповіщення",
   "Notices: New notices": "Сповіщення: нові сповіщення",
   "This media playlist is empty": "Цей медіасписок порожній",
   "Clicks here play on the Announcements layer": "Натискання тут — у шар оголошень",
   "Clicks here play on Announcements; video inputs go behind the words": "Натискання — у шар оголошень; відеовходи — за словами",
   "Plays on Announcements · over the slides": "У шар оголошень · поверх слайдів",
   "1 step": "1 крок",
   "when SoftPresenter opens": "під час запуску SoftPresenter",
   "Run": "Запустити",
   "Stays until taken off": "Доки не приберуть",
   "Play This Playlist": "Відтворити цей список",
   "Muted": "Без звуку",
   "Sound back on": "Увімкнути звук",
   "Run this macro now": "Запустити цей макрос зараз",
   "On stage": "На сцені",
   "Switch the audience screens off?": "Вимкнути екрани для залу?",
   "Switch the stage screens off?": "Вимкнути екрани для сцени?",
   "The congregation sees nothing on them until they are switched on again.": "Церква нічого на них не бачитиме, доки їх знову не ввімкнуть.",
   "The people on the stage see nothing on them until they are switched on again.": "Ті, хто на сцені, нічого на них не бачитимуть, доки їх знову не ввімкнуть.",
   "Switch Off": "Вимкнути",
   "Look Up": "Знайти",
   "Looked up": "Ви шукали",
   "Look it up": "Знайти",
   "A book, chapter and verse": "Книга, розділ і вірш",
   "Type a book, a chapter and a verse in any of the app’s languages, such as John 3:16 or Johannes 3,16. The verses come in the translations chosen at the computer.": "Введіть книгу, розділ і вірш будь-якою з мов програми, як-от Івана 3:16 чи John 3:16. Вірші показуються в перекладах, вибраних на компʼютері.",
   "Tap to show it": "Торкніться, щоб показати",
   "In the Service": "У служінні",
   "Open it in Service": "Відкрити в Служінні",
   "Next item": "Наступний пункт",
   "Looking…": "Пошук…",
   "Open Again": "Відкрити знову",
   "Back": "Назад",
   "Next goes on through the chapter:": "«Далі» веде далі по розділу:",
   "Next:": "Далі:",
   "This is the end: Next changes nothing.": "Це кінець: «Далі» нічого не змінює.",
   "Previous Track": "Попередній трек",
   "Next Track": "Наступний трек",
   "Announcements": "Оголошення",
   "Type the Room’s Code": "Введіть код зали",
   "Sign In with the Password": "Увійти з паролем",
   "Try Again": "Повторити",
   "Another phone is running this room now": "Зараз цією залою керує інший телефон",
   "This phone was signed out when it joined. To run the room again, ask them to leave first: the room’s code comes back on its screen once nobody is running it.": "Коли він приєднався, цей телефон було відключено. Щоб знову керувати залою, спершу попросіть ту людину вийти: код зали повернеться на екран, коли залою ніхто не керує.",
   "This phone was signed out of the room": "Цей телефон відключено від зали",
   "The room’s admin let the room go. Its code is on the room’s screen again.": "Адміністратор звільнив залу. Код знову на екрані зали.",
   "The room was let go": "Залу звільнено",
   "This phone was away for more than 10 minutes, so another phone could join with the room’s code.": "Цього телефона не було на звʼязку понад 10 хвилин, тому інший телефон міг приєднатися за кодом зали.",
   "You left the room": "Ви вийшли із зали",
   "To come back, use the code on the room’s screen.": "Щоб повернутися, скористайтеся кодом на екрані зали.",
   "This phone isn’t running the room any more": "Цей телефон більше не керує залою",
   "To run it again, use the code on the room’s screen.": "Щоб знову керувати нею, скористайтеся кодом на екрані зали.",
   "The main desk has this room": "Цією залою керує головний компʼютер",
   "You can watch. The keys come back when the desk lets go.": "Ви можете дивитися. Кнопки повернуться, коли головний компʼютер звільнить залу.",
   "Room": "Зала",
   "This device is running this room’s screens. Settings, and deleting what is kept on the box, need the password.": "Цей пристрій керує екранами цієї зали. Для налаштувань і видалення того, що зберігається на пристрої зали, потрібен пароль.",
   "Leave This Room": "Вийти з цієї зали",
   "This device stops running the room, and the room’s code comes back on its screen": "Цей пристрій перестане керувати залою, і код зали повернеться на екран",
   "For the room’s admin: everything, with settings": "Для адміністратора зали: усе, разом із налаштуваннями",
   "Something is on the screen": "На екрані щось показується",
   "Nobody can join this room while something is showing. If you leave now, the screen stays as it is until an admin clears it.": "Ніхто не може приєднатися до цієї зали, поки на екрані щось є. Якщо вийти зараз, екран залишиться як є, доки адміністратор його не очистить.",
   "Clear All and Leave": "Очистити все й вийти",
   "This phone couldn’t leave the room. Try again.": "Телефону не вдалося вийти із зали. Спробуйте ще раз.",
   "SoftPresenter said no.": "SoftPresenter відхилив це.",
   "Back to Settings": "Назад до налаштувань",
   "Canva Sync": "Canva Sync",
   "The main computer keeps the screens. To run the room again, use the room’s code once it is back on the screen.": "Екранами керує головний комп’ютер. Щоб знову керувати залою, скористайтеся кодом зали, коли він повернеться на екран.",
   "The file sent to this computer is deleted too. This can’t be undone.": "Файл, надісланий на цей комп’ютер, теж видаляється. Це не можна скасувати.",
   "The file stays where it is on the computer. This can’t be undone.": "Файл залишиться на комп’ютері там, де лежить. Це не можна скасувати.",
   "A camera or computer sending over NDI shows here as soon as it is there.": "Камера або комп’ютер, що передає через NDI, з’явиться тут, щойно стане доступним.",
   "NDI isn’t installed, so cameras and computers on the network don’t show here.": "NDI не встановлено, тому камери й комп’ютери в мережі тут не показуються.",
   "Not sending": "Немає передачі",
   "No signal": "Немає сигналу",
   "NDI not installed": "NDI не встановлено",
   "Looking for video inputs…": "Пошук відеовходів…",
   "No video inputs yet": "Відеовходів ще немає",
   "Still looking on the network…": "Пошук у мережі ще триває…",
   "New inputs show here by themselves": "Нові входи зʼявляються тут самі",
   "Install NDI…": "Встановити NDI…",
   "Already in the strip": "Уже у стрічці медіа",
   "What the screens say. {Clock} is the time; {Timer: Name} is a timer.": "Що показують екрани. {Clock} — час; {Timer: Name} — таймер.",
   "There is no such timer": "Такого таймера немає",
   "It has a picture now": "Зараз зображення є",
   "Video input": "Відеовхід",
   "Waiting for a picture": "Очікування зображення",
   "No picture": "Немає зображення",
   "Waiting": "Очікування",
   "No picture now": "Зараз зображення немає",
   "iPhone, iPad or Mac screen": "Екран iPhone, iPad чи Mac",
   "AirPlay is off": "AirPlay вимкнено",
   "An AirPlay box is on the screens now, so its picture will show at once, with its sound if the box has Sound on.": "На екранах зараз є рамка AirPlay, тому зображення зʼявиться одразу, а якщо в рамці ввімкнено звук, буде чути і його.",
   "Waiting for a device": "Чекаємо на пристрій",
   "AirPlay is switched off": "AirPlay вимкнено",
   "The main computer is in control of this room.": "Цією залою керує головний комп’ютер.",
   "AT THE END": "НАПРИКІНЦІ",
   "STARTS AT": "ПОЧАТОК",
   "ENDS AT": "КІНЕЦЬ",
   "STOP": "СТОП",
   "LOOP": "ПО КОЛУ",
   "NEXT": "ДАЛІ",
   "Drag it into a playlist": "Перетягніть у список",
   "Import songs or slides": "Імпортувати пісні або слайди",
   "Show a message": "Показати повідомлення",
   "Song libraries": "Бібліотеки пісень",
   "The car with the lights on, please": "Чиє авто з увімкненими фарами?",
   "This sample only has": "У цьому зразку є лише",
   "Unmute": "Увімкнути звук",
   "VoxLive": "VoxLive",
   "Words once…": "Швидкий текст…",
   "Books": "Книги",
   "History": "Історія",
   "Page": "Сторінка",
   "Book": "Книга",
   "Old Testament": "Старий Завіт",
   "New Testament": "Новий Завіт",
   "Ch": "Розд.",
   "chapter": "розділ",
   "· ⇧ for a passage": "· ⇧ для уривка",
   "Passages that were on screen are listed here, newest first.": "Тут будуть уривки, що були на екрані, найновіші вгорі.",
   "John 3:16 · Пс 22 · or words": "Ів 3:16 · Пс 22 · або слова",
   "Lists": "Списки",
   "Right-click for another playlist": "Інший список — правою кнопкою миші",
   "Look up a passage and press Show to put it on screen.": "Знайдіть уривок і натисніть «Показати», щоб вивести його на екран.",
   "Tap a verse to show it.": "Торкніться вірша, щоб показати його.",
   "Tap a verse, then tap it again to show it.": "Торкніться вірша, а потім ще раз, щоб показати його.",
   "Look up a passage, then click a verse to put it on screen.": "Знайдіть уривок і клацніть вірш, щоб вивести його на екран.",
   "Look up a passage, then click a verse twice to put it on screen.": "Знайдіть уривок і клацніть вірш двічі, щоб вивести його на екран.",
   "Click a verse to put it on screen. Space and the arrows go on through the chapter.": "Клацніть вірш, щоб показати його на екрані. Пробіл і стрілки ведуть далі розділом.",
   "Click a verse to pick it; click it again to put it on screen. Space and the arrows go on through the chapter.": "Клацніть вірш, щоб вибрати його; ще одне клацання на ньому показує його на екрані. Пробіл і стрілки ведуть далі розділом.",
   "A double-click puts a slide on screen. Within the item already on screen, one click does; on the Bible page it always takes two.": "Подвійне клацання показує слайд на екрані. У пункті, що вже на екрані, досить одного клацання; на сторінці Біблії завжди потрібні два.",
   "As in SoftProjector. Within the item already on screen, one click still shows; on the Bible page it always takes two.": "Як у SoftProjector. У пункті, що вже на екрані, як і раніше досить одного клацання; на сторінці Біблії завжди потрібні два.",
   "Enter puts up the verse with the ring; Space does too while nothing is on screen.": "Enter виводить вірш у рамці; пробіл теж, поки на екрані нічого немає.",
   "Puts this verse on the screens. Where slides go up with a double-click, the first click rings it and the next puts it up.": "Виводить цей вірш на екрани. Якщо слайди показуються подвійним клацанням, перше клацання обводить вірш рамкою, а наступне виводить його.",
   "SoftPresenter is older than this page. Load the page again.": "SoftPresenter старіший за цю сторінку. Завантажте сторінку знову.",
   "This passage reads differently now, so it wasn’t added. Check it, then add it again.": "Цей уривок тепер читається інакше, тому його не додано. Перевірте його й додайте знову.",
   "Verse": {
    "in": [
     [
      ".br-verses",
      "Вірш"
     ],
     [
      ".bkl-nums",
      "Вірш"
     ]
    ],
    "else": "Verse"
   },
   "New Playlist…": "Новий список…",
   "Add to New Playlist…": "Додати до нового списку…",
   "Name": "Назва",
   "Remove": "Вилучити",
   "Delete Playlist": "Видалити список",
   "Create": "Створити",
   "New Song": "Нова пісня",
   "New Slides": "Нові слайди",
   "Start with": "З чого почати",
   "Blank slides": "Порожні слайди",
   "Main Theme": "Основна тема",
   "Loop to First Slide": "Повертатися до першого слайда",
   "CCLI song number": "Номер пісні CCLI",
   "Usual": "Звичайний",
   "New audio playlist": "Новий аудіосписок",
   "In this playlist": "У цьому списку",
   "Start from words you type or paste.": "Почати зі слів, які ви введете або вставите.",
   "Start with one empty slide.": "Почати з одного порожнього слайда.",
   "The song’s words, if you have them: a blank line starts a new slide.": "Слова пісні, якщо вони у вас є: порожній рядок починає новий слайд.",
   "A line in square brackets starts a group; a blank line starts a new slide; -- before a line starts its translation.": "Рядок у квадратних дужках починає частину; порожній рядок починає новий слайд; -- перед рядком починає його переклад.",
   "It starts with one slide. Add more, and what goes on them, in the Edit view.": "Спочатку в ній один слайд. Додати слайди й те, що на них буде, можна в режимі «Редагування».",
   "Who wrote the song, for its copyright line.": "Хто написав пісню: для рядка про авторські права.",
   "The song’s number in the CCLI catalogue, for its copyright line.": "Номер пісні в каталозі CCLI: для рядка про авторські права.",
   "New header": "Новий заголовок",
   "New placeholder": "Нове порожнє місце",
   "What it keeps a place for": "Для чого залишено місце",
   "OK": "OK",
   "Rename playlist": "Перейменувати список",
   "The songs theme": "Тема пісень",
   "Choose a song": "Вибрати пісню",
   "No songs match": "Немає відповідних пісень",
   "Its songs stay in the library.": "Його пісні залишаться в бібліотеці.",
   "Move up": "Перемістити вище",
   "Move down": "Перемістити нижче",
   "Nothing in this service yet.": "У цьому служінні поки нічого немає.",
   "An empty slide to lay out yourself": "Порожній слайд, який ви оформите самі",
   "Type or paste the words. They are split into slides and parts": "Введіть слова або вставте їх. Вони діляться на слайди й частини",
   "Its name in the library.": "Назва в бібліотеці.",
   "The theme its slides are drawn with.": "Тема, з якою малюватимуться слайди.",
   "Make it and open its slides.": "Створити й відкрити слайди.",
   "Worship": {
    "in": [
     [
      "#askVal",
      "Прославлення"
     ]
    ],
    "else": "Worship"
   },
   "Sermon slides": {
    "in": [
     [
      "#askVal",
      "Слайди проповіді"
     ]
    ],
    "else": "Sermon slides"
   },
   "Sunday Morning": {
    "in": [
     [
      "#askVal",
      "Неділя вранці"
     ]
    ],
    "else": "Sunday Morning"
   },
   "Sunday Evening": {
    "in": [
     [
      "#askVal",
      "Неділя ввечері"
     ]
    ],
    "else": "Sunday Evening"
   },
   "Changing songs, libraries and settings is done at the computer for now. Running the show and arranging playlists work from here.": "Пісні, бібліотеки й налаштування поки що змінюють за компʼютером. Керувати служінням і складати списки можна звідси.",
   "It is open now, so another playlist opens in its place.": "Зараз він відкритий, тому замість нього відкриється інший список.",
   "That changed since this page last showed it. Look again, then try.": "Відтоді, як сторінка востаннє це показала, сталися зміни. Подивіться ще раз і спробуйте знову.",
   "Undo at the computer puts this back.": "Повернути можна командою «Скасувати» на компʼютері.",
   "The usual look": "Звичайний вигляд",
   "Up": {
    "in": [
     [
      ".ph-ed-row",
      "Вгору"
     ]
    ],
    "else": "Up"
   },
   "Down": {
    "in": [
     [
      ".ph-ed-row",
      "Вниз"
     ]
    ],
    "else": "Down"
   },
   "Keep It Until Switched Back": "Залишити, доки не повернете назад",
   "Show the screens in": "Показувати екрани у версії",
   "Pick a song on the left to see its slides.": "Виберіть пісню ліворуч, щоб побачити її слайди.",
   "Place in the video": "Місце у відео",
   "None": "Нічого",
   "Change": "Змінити",
   "Turn Off": "Вимкнути",
   "Turn On": "Увімкнути",
   "On": "Увімк",
   "After this song": "Після цієї пісні",
   "After this": "Після цього",
   "Start Over": "Спочатку",
   "Paused": "На паузі",
   "Find a song": "Знайти пісню",
   "on screen": "на екрані",
   "All messages": "Усі повідомлення",
   "All timers": "Усі таймери",
   "Sound On": "Увімкнути звук",
   "Sound Off": "Вимкнути звук",
   "Add": "Додати",
   "Show All": "Показати все",
   "Show the slide as after its last step": "Показати слайд як після останнього кроку"
  },
  "patterns": [
   {
    "re": "^Waiting for a picture from (.+)$",
    "to": "Очікування зображення від {1}",
    "key": "page.input_waiting"
   },
   {
    "re": "^(\\d*(?:[05-9]|1[1-4])) steps$",
    "to": "{1} кроків",
    "key": "slides.tag.steps"
   },
   {
    "re": "^((?:\\d*[02-9])?[2-4]) steps$",
    "to": "{1} кроки",
    "key": "slides.tag.steps"
   },
   {
    "re": "^((?:\\d*[02-9])?1) steps$",
    "to": "{1} крок",
    "key": "slides.tag.steps"
   },
   {
    "re": "^No picture from (.+)$",
    "to": "Немає зображення від {1}",
    "key": "page.input_none"
   },
   {
    "re": "^macOS kept SoftPresenter from reading these saved sign-ins: (.+?)\\. Nothing is lost\\. Press Try Again, and when macOS asks, choose Always Allow and type this Mac’s password\\. It asks once for each\\.$",
    "to": "macOS не дала SoftPresenter прочитати збережені входи: {1}. Нічого не втрачено. Натисніть «Повторити» і, коли macOS запитає, виберіть «Дозволяти завжди» та введіть пароль цього Mac. Вона запитає по одному разу для кожного.",
    "key": "notices.keychain.denied_many"
   },
   {
    "re": "^macOS kept SoftPresenter from reading the saved sign-in for (.+?)\\. Nothing is lost\\. Press Try Again, and when macOS asks, choose Always Allow and type this Mac’s password\\.$",
    "to": "macOS не дала SoftPresenter прочитати збережений вхід для {1}. Нічого не втрачено. Натисніть «Повторити» і, коли macOS запитає, виберіть «Дозволяти завжди» та введіть пароль цього Mac.",
    "key": "notices.keychain.denied_one"
   },
   {
    "re": "^Nothing was found for “(.+)”\\. Type a book, a chapter and a verse\\.$",
    "to": "За запитом «{1}» нічого не знайдено. Введіть книгу, розділ і вірш.",
    "key": "page.bible.nothing"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then the next item$",
    "to": "{1} · потім наступний пункт",
    "key": "page.media.long_next"
   },
   {
    "re": "^(.+) \\(⌥(\\d), then 1 to 9 for what is in it\\)$",
    "to": "{1t} (⌥{2}, потім 1 … 9 усередині вкладки)",
    "key": "page.tool_tab.hint"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then clears$",
    "to": "{1} · потім зникне",
    "key": "page.media.long_clears"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · then stops$",
    "to": "{1} · потім зупиниться",
    "key": "page.media.long_stops"
   },
   {
    "re": "^(\\d+) items · click to play them round$",
    "to": "Пунктів: {1} · клацніть, щоб відтворювати по колу",
    "key": "page.slides.click_to_play"
   },
   {
    "re": "^(\\d+) items · tap to play them round$",
    "to": "Пунктів: {1} · торкніться, щоб відтворювати по колу",
    "key": "page.slides.tap_to_play"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long · loops$",
    "to": "{1} · по колу",
    "key": "page.media.long_loops"
   },
   {
    "re": "^Delete (.+?) from the media bin\\?$",
    "to": "Видалити {1} з медіатеки?",
    "key": "dialogs.delete_media"
   },
   {
    "re": "^Running SoftPresenter as (.+)$",
    "to": "Ви керуєте SoftPresenter із пристрою {1}",
    "key": "page.conn.as"
   },
   {
    "re": "^leaves after (\\d+(?:\\.\\d+)?)s$",
    "to": "зникне через {1} с",
    "key": "page.message.leaves_after"
   },
   {
    "re": "^Clears itself after (\\d+)s$",
    "to": "Зникне само через {1} с",
    "key": "page.prop.clears_after"
   },
   {
    "re": "^(\\d+:\\d\\d(?::\\d\\d)?) long$",
    "to": "Тривалість {1}",
    "key": "page.media.long"
   },
   {
    "re": "^Add to “(.+)” as a Slide$",
    "to": "Додати до «{1}» як слайд",
    "key": "page.media.add_as_slide"
   },
   {
    "re": "^Notices: (\\d+) need you$",
    "to": "Сповіщень, що чекають на вас: {1}",
    "key": "page.notices.many"
   },
   {
    "re": "^(.+), (\\d+(?:\\.\\d+)?) s$",
    "to": "{1t}, {2} с",
    "key": "page.transition.comma_time"
   },
   {
    "re": "^Counts down from (.+?)$",
    "to": "Зворотний відлік від {1}",
    "key": "tools.timer.down_from"
   },
   {
    "re": "^Add to Playlist “(.+)”$",
    "to": "Додати до списку «{1}»",
    "key": "page.media.add_to_playlist"
   },
   {
    "re": "^(.+) (\\d+(?:\\.\\d+)?)s$",
    "to": "{1t} {2} с",
    "key": "page.transition.time"
   },
   {
    "re": "^Notices: 1 needs you$",
    "to": "Сповіщення: 1 чекає на вас",
    "key": "page.notices.one"
   },
   {
    "re": "^CCLI Licence # (.+)$",
    "to": "Ліцензія CCLI № {1}",
    "key": "page.song.ccli"
   },
   {
    "re": "^Step (.+?) of (.+?)$",
    "to": "Крок {1} із {2}",
    "key": "right.preview.build"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?) s$",
    "to": "{1} с",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(\\d+(?:\\.\\d+)?)s$",
    "to": "{1} с",
    "key": "common.seconds_unit"
   },
   {
    "re": "^(.+?) libraries$",
    "to": "{1} бібліотеках",
    "key": "setup.ready.libraries"
   },
   {
    "re": "^(.+) · details$",
    "to": "{1} · відомості",
    "key": "page.song.details"
   },
   {
    "re": "^(\\d+) of (\\d+)$",
    "to": "{1} з {2}",
    "key": "slides.tag.step_of"
   },
   {
    "re": "^Bible · (.+)$",
    "to": "Біблія · {1}",
    "key": "page.find.bible_tag"
   },
   {
    "re": "^Add to (.+?)$",
    "to": "Додати до «{1}»",
    "key": "left.song.add_to"
   },
   {
    "re": "^(.+?) tracks$",
    "to": "{1} треки",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^(.+?) slides$",
    "to": "{1} слайди",
    "key": "edit.slides.dragged"
   },
   {
    "re": "^Song · (.+)$",
    "to": "Пісня · {1}",
    "key": "find.tag.song_group"
   },
   {
    "re": "^(.+?) items$",
    "to": "{1} пункти",
    "key": "media.items"
   },
   {
    "re": "^(.+?) songs$",
    "to": "{1} пісні",
    "key": "integrations.songbooks.songs"
   },
   {
    "re": "^(.+?) track$",
    "to": "{1} трек",
    "key": "tools.audio.tracks"
   },
   {
    "re": "^Start (.+?)$",
    "to": "Запустити {1}",
    "key": "tools.steps.timer_start"
   },
   {
    "re": "^(\\d+) steps$",
    "to": "Кроків: {1}",
    "key": "page.macro.steps"
   },
   {
    "re": "^(.+?) verse$",
    "to": "{1} вірш",
    "key": "biblepage.found.verses"
   },
   {
    "re": "^(\\d+) verses$",
    "to": "Віршів: {1}",
    "key": "biblepage.found.verses"
   },
   {
    "re": "^(.+?) video$",
    "to": "{1} відео",
    "key": "notices.pack.videos_plain"
   },
   {
    "re": "^Delete “(.+)”\\?$",
    "to": "Видалити «{1}»?",
    "key": "page.playlist.delete_ask"
   },
   {
    "re": "^Remove (\\d+) Items from Playlist$",
    "to": "Вилучити зі списку ({1})",
    "key": "left.item.remove_many"
   },
   {
    "re": "^Move (\\d+) Up$",
    "to": "Перемістити вище ({1})",
    "key": "left.item.move_up_many"
   },
   {
    "re": "^Move (\\d+) Down$",
    "to": "Перемістити нижче ({1})",
    "key": "left.item.move_down_many"
   },
   {
    "re": "^Another playlist has the same name\\. This one is number (\\d+) in the list; items in it: (\\d+)\\.$",
    "to": "Є ще один список із такою назвою. Цей — номер {1} за порядком; пунктів у ньому: {2}.",
    "key": "page.playlist.which_of_two"
   },
   {
    "re": "^1 step$",
    "to": "1 крок",
    "key": "slides.tag.steps"
   }
  ],
  "keys": {
   "Shift": "Shift"
  },
  "format": {
   "decimal": ",",
   "group": " ",
   "group_from": 4,
   "quote_open": "«",
   "quote_close": "»"
  }
 }
};
'use strict';
// The remote page in the app's language (designed 24 November). The page's words are written in English in the code; this
// puts them in the language the app is set to, from a table built out of the app's own tables (translation-review/es:
// build-remote-table.js → remote-words.js). The page never chooses: the app's choice comes in the served page
// (window.SP_LANGUAGE) and then live in the status (parts.app), so a team reads the same words as the operator.
//
// Content is never touched: song words and titles, names, files, verses, keys, anything typed or anything the app sends.
// Each word keeps its English, so switching back, or to another language, starts from the English every time.
// With English, or a language the table doesn't have, nothing changes at all.

const UI_LANGS = ['en', 'de', 'es', 'ru', 'uk'];
// What is content: langtool's list (less the keys: a key's name is a word of the page's, "Space" is Espacio, Shift is
// Mayús), and the remote page's own (a message's words, a header's name, a group's name on a
// slide, the running timer's name and time). The harvest of the page's words reads this same line.
const UI_CONTENT = '.lv-macro .t b, .thumb, #canvas, .canvas, .ob, .sl-words, .tt, .clip:not(.sh-addtile) .nm, .grp-h b, .verse, .vt, input, textarea, select option[value=""] ~ option, .st-key, .readout .txtline, #found .t, .ed-songs .t, .plbtn > span, .sh-src .t:not(.sh-allnm), .mono.num, .item .num, script, style, svg, .cat-words, .bi-hit, .lv-name, .lv-tname, .lv-track .t, [data-c="audioPl"] option, .card .t b, .card .t span, .sh-hrow .hn, .sh-head, .strip .lbl:not(.say), #found .fd-row b, #found .fd-row em, #runTimer, #remotetest, #selftest, .ph-words, .rm-content, .bb-name b, .bb-short, .bb-lang b, .sh-easy .w, .sh-trow .w, .vd-file b';
const UI_ATTRS = ['title', 'placeholder', 'aria-label'];

const UI = (() => {
  let lang = 'en', words = null, format = null, titleSrc = null;
  const srcText = new WeakMap(), outText = new WeakMap();      // a text node → its English, and what was last written in it
  const srcAttr = new WeakMap();                               // an element → { attr: { src, out } }
  const isContent = el => !!(el && el.closest && !(el.hasAttribute && el.hasAttribute('data-say')) && el.closest(UI_CONTENT));      // data-say: the page's own words, set inside a place that otherwise holds content
  // A number as the language writes it: "13,613" → "13.613" (grouped from five figures), "0.4" → "0,4"
  const num = s => { if (!format) return s; const m = /^(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?$/.exec(s); if (!m) return s;
    const whole = m[1].replace(/,/g, ''), grouped = whole.length >= (format.group_from || 4) ? whole.replace(/\B(?=(\d{3})+(?!\d))/g, format.group || ',') : whole;
    return grouped + (m[2] != null ? (format.decimal || '.') + m[2] : ''); };
  // One English word, two meanings: the word where it stands ("Cut" in the bar under the slides is Corte, in a menu Cortar)
  const inPlace = (w, el) => { for (const [sel, es] of w.in) if (el && el.closest && el.closest(sel)) return es; return w.else; };
  const say = (en, el) => {
    const t = en.replace(/\s+/g, ' ').trim(); if (!t || !words) return en;
    const lead = en.match(/^\s*/)[0], tail = en.match(/\s*$/)[0];
    if (Object.prototype.hasOwnProperty.call(words.exact, t)) { const w = words.exact[t]; return lead + (typeof w === 'string' ? w : inPlace(w, el)) + tail; }
    // A sentence with values: each value as the language writes numbers, or ("{1t}") a word of the page's own put in the language too
    if (el && el.closest && el.closest('kbd, .kh') && words.keys) { const k = t.replace(/\b(Shift|Ctrl|Alt)\b/g, w => words.keys[w] || w); if (k !== t) return lead + k + tail; }      // "Ctrl+Shift+Z" → "Ctrl+Mayús+Z"
    for (const p of words.patterns) { const m = p.re.exec(t); if (m) return lead + p.to.replace(/\{(\d+)(t?)\}/g, (_, i, tr) => tr ? say(m[+i], el).trim() : num(m[+i])) + tail; }
    return en;
  };
  function textNode(n) {
    if (isContent(n.parentElement)) return;
    const now = n.nodeValue, src = outText.get(n) === now ? srcText.get(n) : now;      // written by someone else since: that is the new English
    srcText.set(n, src); const out = lang === 'en' ? src : say(src, n.parentElement);
    outText.set(n, out); if (out !== now) n.nodeValue = out;
  }
  function attrs(el) {
    if (!el.getAttribute) return;
    const field = el.matches && el.matches('input, textarea');
    if (isContent(el) && !field) return;
    let rec = srcAttr.get(el); if (!rec) srcAttr.set(el, rec = {});
    for (const a of UI_ATTRS) {
      if (field && a !== 'placeholder' && a !== 'aria-label' && a !== 'title') continue;
      const now = el.getAttribute(a); if (now == null) continue;
      const r = rec[a], src = r && r.out === now ? r.src : now, out = lang === 'en' ? src : say(src, el);
      rec[a] = { src, out }; if (out !== now) el.setAttribute(a, out);
    }
  }
  function pass(root) {
    if (!root) return;
    if (root.nodeType === 3) return textNode(root);
    if (root.nodeType !== 1 && root.nodeType !== 9) return;
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let n = walk.nextNode(); n; n = walk.nextNode()) textNode(n);
    if (root.nodeType === 1) attrs(root);
    for (const el of root.querySelectorAll ? root.querySelectorAll('*') : []) attrs(el);
  }
  let watching = false;
  function watch() {
    if (watching || typeof MutationObserver !== 'function') return; watching = true;
    new MutationObserver(ms => { if (lang === 'en' && !words) return;
      for (const m of ms) {
        if (m.type === 'childList') m.addedNodes.forEach(pass);
        else if (m.type === 'characterData') textNode(m.target);
        else if (m.type === 'attributes') attrs(m.target);
      } }).observe(document, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: UI_ATTRS });
  }
  // The language the app is set to, and its number format. Anything but the four codes is English.
  function set(code, fmt) {
    const next = UI_LANGS.includes(code) ? code : 'en';
    const table = next !== 'en' && typeof REMOTE_WORDS === 'object' && REMOTE_WORDS[next] ? REMOTE_WORDS[next] : null;
    format = fmt && typeof fmt === 'object' ? { decimal: String(fmt.decimal || '.').slice(0, 2), group: String(fmt.group == null ? ',' : fmt.group).slice(0, 2), group_from: Number(fmt.group_from) || 4 }
      : table && table.format ? table.format : null;
    const was = lang; lang = table ? next : 'en';
    words = table ? { exact: table.exact, keys: table.keys || null, patterns: (table.patterns || []).map(p => ({ re: new RegExp(p.re), to: p.to })) } : null;
    document.documentElement.lang = table ? next : 'en';
    if (lang !== 'en' || was !== 'en') {
      watch(); pass(document.body);
      if (titleSrc == null) titleSrc = document.title;
      document.title = lang === 'en' ? titleSrc : say(titleSrc);
    }
    return lang;
  }
  return { set, get lang() { return lang; }, say: en => (lang === 'en' ? en : say(en)) };
})();
// The served page says the app's language before anything else; in the prototype, ?uilang= stands in for it
UI.set(window.SP_LANGUAGE || new URLSearchParams(location.search).get('uilang') || 'en');
(function () {
  const form = document.getElementById("signin");
  const field = document.getElementById("password");
  const said = document.getElementById("said");
  // The button waits for this script, so pressing Enter early can never send the password some other way.
  document.getElementById("signinGo").disabled = false;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    said.textContent = "Signing in…";
    try {
      const answer = await fetch("/api/login", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ password: field.value }),
        credentials: "same-origin",
      });
      const reply = await answer.json().catch(() => ({}));
      if (answer.ok && reply.ok) {
        field.value = "";
        location.replace("/");
        return;
      }
      said.textContent = reply.text || "Could not sign in.";
    } catch (problem) {
      said.textContent = "The computer didn't answer.";
    }
  });
})();
