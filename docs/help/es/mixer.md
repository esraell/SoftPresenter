# Conectar una mesa de mezclas CQ de Allen & Heath

La mesa admite una sola conexión de control. Mientras la tiene SoftPresenter, ningún otro programa puede usarla, así que primero desactiva la conexión con la mesa en cualquier otro programa que la use.

1. Abre **Ajustes › Integraciones › Allen & Heath CQ**.
2. Escribe la dirección IP de la mesa y pulsa **Conectar**.
3. En **Canales** aparecen los canales, con sus silencios y niveles.

SoftPresenter solo lee la mesa hasta que permitas más en **Lo que SoftPresenter puede hacer**. Nunca pone un nivel por encima de **Nivel máximo, en dB**.

**Soltar** deja libre la conexión para que otro programa la use.

## Micrófonos que siguen a la cámara

1. [Conecta también el ATEM](atem.md).
2. En **Lo que SoftPresenter puede hacer**, activa **Silencios**.
3. En **Los micrófonos siguen a la cámara**, cada cámara tiene una fila. En **Abre**, escribe los canales que se abren cuando entra en programa, y en **Cierra**, los que se silencian. Sepáralos con comas: `1, 2`.
4. Activa **Automatizaciones de la mesa**. Nada cambia hasta el siguiente corte.

Un micrófono que alguien acaba de silenciar o abrir en la mesa se queda como está. Para detener la automatización en cualquier momento, desactiva **Automatizaciones de la mesa**.

Pruébalo antes de un culto, con alguien en la mesa.
