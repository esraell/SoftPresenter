# Ein CQ-Mischpult von Allen & Heath verbinden

Das Mischpult nimmt nur eine Steuerverbindung an. Solange SoftPresenter sie hat, bekommt kein anderes Programm sie. Schalte deshalb zuerst die Verbindung zum Mischpult in jedem anderen Programm aus, das es benutzt.

1. Öffne **Einstellungen › Integrationen › Allen & Heath CQ**.
2. Gib die IP-Adresse des Mischpults ein und klicke auf **Verbinden**.
3. Unter **Kanäle** erscheinen die Kanäle mit Stummschaltung und Pegel.

SoftPresenter liest das Mischpult nur, bis du unter **Was SoftPresenter tun darf** mehr erlaubst. Es stellt nie einen Pegel über die **Pegel-Obergrenze, in dB**.

**Loslassen** gibt die Verbindung frei, damit ein anderes Programm sie nehmen kann.

## Mikrofone, die der Kamera folgen

1. [Verbinde auch den ATEM](atem.md).
2. Schalte unter **Was SoftPresenter tun darf** die **Stummschaltungen** ein.
3. Unter **Mikrofone folgen der Kamera** hat jede Kamera eine Zeile. Trage bei **Öffnet** die Kanäle ein, die aufgehen, wenn sie ins Programm kommt, und bei **Schließt** die, die stumm werden. Trenne sie durch Kommas: `1, 2`.
4. Schalte **Mischpult-Automatik** ein. Bis zum nächsten Schnitt ändert sich nichts.

Ein Mikrofon, das gerade jemand am Mischpult stumm geschaltet oder geöffnet hat, bleibt, wie es ist. Um die Automatik zu stoppen, schalte **Mischpult-Automatik** aus. Das geht jederzeit.

Probiere es vor einem Gottesdienst aus, mit jemandem am Mischpult.
