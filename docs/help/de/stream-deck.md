# Die Präsentation mit einem Stream Deck XL steuern (Linux)

Unter Linux kann SoftPresenter seine eigenen Tasten auf ein Stream Deck XL legen, ohne ein weiteres Programm. Andere Modelle sind noch nicht ausprobiert. Auf dem Mac und unter Windows gibt es das noch nicht.

1. Schließe das Stream Deck an den Computer an.
2. Öffne **Einstellungen › Integrationen › Stream Deck**. Das Gerät steht unter **Stream Decks**.
3. Schalte es ein.

Die Tasten sind **Zurück**, **Weiter** und **Ausblenden**, danach kommen deine Grafiken und deine Makros. Die Taste einer Grafik leuchtet, solange die Grafik auf den Bildschirmen ist. Passen nicht alle auf das Gerät, blättern die letzten zwei Tasten um.

**Helligkeit** stellt ein, wie hell die Tasten sind.

**Benutzt ein anderes Programm das Stream Deck,** nennt SoftPresenter es und übernimmt das Gerät, sobald das Programm geschlossen ist. Schalte das Gerät hier aus, um es dem anderen Programm zu lassen.

**Steht dort, dass dieses Benutzerkonto es nicht benutzen darf,** zieh das Stream Deck ab und steck es wieder an, während du am Computer angemeldet bist. Hast du SoftPresenter selbst aus dem Quellcode gebaut, installiere zuerst [diese Regel](../../../packaging/linux/udev/70-softpresenter-streamdeck.rules). Wie, steht in der Datei (auf Englisch).

Wie du eigene Tasten machst, steht unter [A Stream Deck](../../cli.md#a-stream-deck) in der Anleitung zur Befehlszeile (auf Englisch).
