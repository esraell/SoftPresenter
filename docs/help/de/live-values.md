# Eine Summe oder Liste aus einem anderen Programm zeigen

Der Stand einer Spendenaktion, ein Name oder eine Liste mit Gebetsanliegen kann auf einer Folie stehen und sich mit den Zahlen ändern. SoftPresenter nennt das Live-Werte.

Noch werden sie über die Befehlszeile eingerichtet. Dafür braucht es jemanden, der sich im Terminal auskennt. Danach muss im Gottesdienst niemand mehr etwas daran tun.

Dieses Beispiel zeigt eine Summe auf Folie 1 einer Präsentation namens Fundraiser:

1. Lege den Wert an:

       sp value add raised kind=number 'suffix= €'

2. Schreibe in ein Textfeld der Folie den Text und den Namen des Werts in geschweiften Klammern: `Bisher gesammelt: {raised:money}`
3. Lass das Textfeld den Live-Werten folgen:

       sp slide link Fundraiser 1 main fields

4. Setze die Zahl. Die Folie auf den Bildschirmen ändert sich sofort:

       sp value set raised 15200

SoftPresenter kann die Zahlen auch selbst holen, von einer Webadresse oder aus einer Datei. Wie das geht, steht in [Live values: sources](../../live-values-sources.md) (auf Englisch).

Eine [Spendenaktion mit Fortschrittsbalken, Fotos und Gebetsanliegen](../../examples/fundraiser/README.md) liegt zum Ausprobieren bereit. Alle Befehle stehen in der [Anleitung zur Befehlszeile](../../cli.md#live-values) (beides auf Englisch).

**Im Stream** hat ein Live-Wert eine eigene Overlay-Seite: siehe [Den Text über deinem Stream zeigen](overlays.md).
