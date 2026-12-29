# 003. MIT para el código de Undaload

[English](003-licencia.en.md)

*Esto explica una decisión. No es asesoría legal.*

Aceptada en diciembre de 2026.

**El problema.** Elegir una licencia para lo nuestro que no choque con lo ajeno, y que quien mire sepa qué es de cada cual.

**Qué se decidió.** El código de Undaload va con [MIT](../../LICENSE): se puede usar, cambiar, vender y meter en otro programa, también cerrado, con una condición: conservar el aviso.

## Qué es de cada cual

| Qué | Dónde está | Licencia |
|---|---|---|
| Undaload: el código, los iconos y los textos | En este repositorio | MIT |
| rqbit, en la variante de BoltTorrent | Copiado en `vendor/`, con cambios señalados | Apache-2.0. Conserva la suya y sus avisos |
| Las demás bibliotecas | Dentro de la app al compilarla | MIT, Apache-2.0, BSD y otras que dejan hacer lo mismo. Dos llevan MPL-2.0 y se usan sin tocarlas |
| Las letras Inter, IBM Plex Mono, OpenDyslexic y Fredoka | Dentro de la app | OFL: van con un programa, no se venden sueltas |
| aMule, ClamAV, FFmpeg, yt-dlp, mpv, gallery-dl, ScummVM y Mast | **Ni en el repositorio ni en la app.** Los descarga cada Mac de su sitio oficial | GPL o AGPL casi todos. La lista entera, en [licencias.md](../licencias.md) |

Nada de lo que va dentro es GPL, y `scripts/licencias.py` para cualquier cambio que lo traiga.

## Y mpv, que es GPL y se carga dentro

mpv es el caso delicado. No se reparte con Undaload, pero el reproductor lo carga en su proceso una vez descargado, y la compilación que se baja va con GPL-3.0 o posterior.

La GPL pone condiciones **al repartir**, no al usar. Quien usa Undaload junta las dos cosas en su Mac, para sí, y eso la GPL lo deja hacer sin pedir nada. Nosotros repartimos solo lo nuestro: mpv no va en la app, ni en el `.dmg`, ni en este repositorio.

**MIT puede ir dentro de una obra GPL, pero no al revés.** Si alguien reparte las dos cosas juntas, por ejemplo una app con mpv ya dentro, el conjunto tiene que ir con la GPL: entregarlo con esa licencia, ofrecer el código de todo y no cerrarlo. Como dentro hay bibliotecas Apache-2.0, tendría que ser la versión 3. Nuestro código se lo permite. Otra salida es compilar mpv sin sus partes GPL (`-Dgpl=false`), y entonces es LGPL.

Con los demás es más sencillo: son programas aparte. Se pueden poner al lado, cada uno con su licencia y con su código a disposición de quien lo reciba.

## Qué se descartó

| Opción | Por qué no |
|---|---|
| Apache-2.0 | Muy parecida, con más texto. Aporta una cláusula de patentes que aquí no hace falta |
| GPL-3.0 | Obligaría a abrir las versiones de otros. Se prefiere que cualquiera pueda usar el código |

**Lo que cuesta.** Alguien puede cerrar una copia, también de la parte que analiza y encierra lo que se baja. Lo nuestro seguirá abierto.
