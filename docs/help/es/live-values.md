# Mostrar un total o una lista de otro programa

El total de una colecta, un nombre o una lista de peticiones de oración pueden estar en una diapositiva y cambiar con los datos. SoftPresenter los llama valores en directo.

Por ahora se preparan desde la línea de comandos, así que hace falta alguien que se maneje bien en un terminal. Después, nadie tiene que tocar nada durante el culto.

Este ejemplo muestra un total en la diapositiva 1 de una presentación llamada Fundraiser:

1. Crea el valor:

       sp value add raised kind=number 'prefix=$'

2. Escribe el texto en un cuadro de texto de la diapositiva, con el nombre del valor entre llaves: `Recaudado hasta ahora: {raised:money}`
3. Haz que el cuadro siga los valores en directo:

       sp slide link Fundraiser 1 main fields

4. Pon la cifra. La diapositiva cambia al momento en las pantallas:

       sp value set raised 15200

SoftPresenter también puede traer las cifras por sí solo, de una dirección web o de un archivo. Se explica en [Live values: sources](../../live-values-sources.md) (en inglés).

Hay una [colecta con barra de progreso, fotos y peticiones de oración](../../examples/fundraiser/README.md) lista para probar. Todos los comandos están en la [guía de la línea de comandos](../../cli.md#live-values) (ambas en inglés).

**En una emisión,** un valor en directo tiene su propia página de superposición: mira [Mostrar la letra sobre tu emisión](overlays.md).
