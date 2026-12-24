# Llevar la presentación con un Stream Deck XL (Linux)

En Linux, SoftPresenter puede poner sus propias teclas en un Stream Deck XL, sin ningún otro programa. Otros modelos no se han probado. En Mac y Windows todavía no está disponible.

1. Conecta el Stream Deck al ordenador.
2. Abre **Ajustes › Integraciones › Stream Deck**. El aparato aparece en **Stream Decks**.
3. Actívalo.

Las teclas son **Anterior**, **Siguiente** y **Borrar**, y después tus gráficos y tus macros. La tecla de un gráfico está encendida mientras el gráfico está en las pantallas. Si no caben todas, las dos últimas teclas pasan de página.

**Brillo** ajusta la luz de las teclas.

**Si otro programa está usando el Stream Deck,** SoftPresenter dice cuál es y toma el aparato cuando ese programa se cierra. Desactívalo aquí para dejárselo al otro programa.

**Si dice que no se pudo abrir** y ningún otro programa lo tiene, puede que tu cuenta no tenga permiso para usarlo. Quien se encarga del ordenador puede instalar [esta regla](../../../packaging/linux/udev/70-softpresenter-streamdeck.rules). El archivo explica cómo (en inglés).

Para crear tus propias teclas, mira [A Stream Deck](../../cli.md#a-stream-deck) en la guía de la línea de comandos (en inglés).
