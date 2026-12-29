# Undaload — ICONS.md

Contrato del set de iconos. Quien dibuje uno nuevo parte de aquí.

## Origen

Set propio. Estilo **Marea dentro**: una silueta firme, con el peso del texto que la acompaña, y agua dentro. Sale de la ola viva y de las portadas de puntos. Se comparó con otras dos direcciones, «Trazo que rompe» (una línea que acaba en rizo: seis rizos parecidos, y la lupa dejaba de serlo) y «Canto rodado» (macizos partidos por una ola: el corte pesaba más que el objeto).

El agua dice algo:

| Estado | Dibujo |
|---|---|
| Normal | agua hasta la mitad |
| Elegido o puesto | lleno: el gemelo macizo |
| Apuntado | el fondo del control; en los grandes, una ola que los recorre |
| Apagado | vacío (`-vacio`), con la tinta de lo apagado; hoy solo hay dos que se apagan |
| Sin empezar, o sin saber aún | vacío |
| Bajando | hasta donde lleva |

## Reglas (unidades de viewBox)

- **Tres clases de dibujo**

  | | Línea y vacío | Lleno (`-lleno`) | Grande (`-grande`) |
  |---|---|---|---|
  | Se enseña a | 14–24 puntos | 14–24 puntos | 32–48 puntos |
  | Lienzo | 24 | 24 | 48 |
  | Área viva, trazo incluido | 2,5–21,5 | 2,5–21,5 | 5–43 |
  | Trazo | 1,75 | 1,75 fuera del macizo | 2,25 |

- **Extremos y uniones** redondos. Radio 2,5 en cuerpos y 1,25 en piezas; en los grandes, 5 y 2 a 2,8.
- **Color**: `currentColor`. El agua, el mismo color al 0,30: ningún otro tono.
- **Agua en reposo**: hasta la mitad justa de cada cuerpo, en todos. La ola tiene el periodo (12,5), la fase y la altura (±0,95) fijos en el lienzo, no en el icono: en una columna de iconos es la misma marea. En cuerpos de menos de 6 de alto, o muy estrechos, va llana.
- **Quién lleva agua**: las cosas, los sitios y los estados que tienen un dentro. Lo que se hace (flechas, más, cruz, volver, copiar) y los mandos de un reproductor o un visor van en línea limpia, aunque tengan cuerpo cerrado.
- **Huecos**: ≥ 1,5 entre piezas. Lo que se abre en un macizo mide 1,9 (1,6 si es un brillo): a la vista, un corte se estrecha.
- **Cuerpo**: trazado cerrado, sin `fill` y el primero.
- **Centro**: en 12 (24 en los grandes), por su caja o, si es asimétrico, por su masa.
- **Modificadores**: van dentro del cuerpo, centrados, no en una esquina.
- **Marcas ajenas**: no se dibujan. Una fuente lleva el icono de la clase de sitio que es (`vista/fuentes.rs`, `icono_de`).

## Proceso

Los trazos de cada icono están en `fuente/iconos.mjs` y los de los grandes, en `fuente/grandes.mjs`. `fuente/dibujar.mjs` los convierte en los SVG de esta carpeta y su copia exacta en `assets/icons/`: recorta el agua, engorda los macizos y abre los cortes con `paper` y `paperjs-offset`.

```sh
cd design/icons/fuente && pnpm install && node dibujar.mjs
scripts/icono.py               # pasa los huecos de los grandes a assets/iconos-agua.png
scripts/icono.py --comprobar   # va en scripts/check.sh; no necesita Node
```

`--comprobar` mide lienzo, grosor, tono, área viva, centro, simetría (los que la declaran con `eje`), que no haya dos casi iguales, que las dos copias coincidan y que cada icono tenga sitio en la app. Los que aún no tienen sección se quedan aquí, apuntados en `fuente/sin-sitio.json`, y no van en la app: al usar uno, se quita de esa lista, se vuelve a dibujar y se añade a `icons.rs`. Los grandes que solo están por la lámina van en `icons::por_venir`: falla también si uno de esos ya se usa.

## Los grandes

Su SVG es solo la silueta. El agua la pone `vista/trama.rs` con puntos en celdas de dos puntos de pantalla, así que caen en píxeles enteros a cualquier tamaño: el mismo tramado y las mismas tintas que las portadas. Al señalarlos los recorre una ola; quietos no piden fotogramas, y con «Reducir movimiento» o en modo tranquilo la ola no sale. En Descargas el agua llega hasta donde va la descarga; si está parada o tiene algo que decir, es de un solo color.

## Movimiento

- Al elegir una sección, el agua sube y la llena, en 0,26 s.
- Al empezar una descarga, la flecha de Descargas cae en su cubeta, en 0,6 s y con un rebote mínimo (`trama::Caida`). Por eso ese icono va en piezas: `descarga-flecha`, `descarga-cubeta` y `descarga-cubeta-lleno`.
- Al salir limpia una descarga, una ola recorre su icono, una sola vez.
- En el Dock y en la barra de menús el agua sube por la ola con el avance del conjunto.
- Todo cambia sin más con «Reducir movimiento».

## Tamaños

14 en una línea de estado, 16 en filas y categorías, 18 en la barra lateral y en Fuentes, 20 en avisos. 40 en la fila de Descargas, en las cabeceras de Ajustes y en un aviso que ocupa el panel; 48 donde preside, y 32 en las familias de Fuentes. A 16, el trazo mide 1,17 puntos y el palo de la letra de al lado, a 13, algo más de 1.

El aviso de vídeo que no se abre pasó de 28 a 40, y soltar algo en la ventana, de 40 a 48: por debajo de 32 no cabe la trama.

## Vecinos

Renderizar junto a `lupa.svg`, `pelicula.svg` y `volver.svg`; los grandes, junto a `pelicula-grande.svg` y `libro-grande.svg`.

## Marca e icono de la app

Los dibuja `scripts/icono.py`, con las curvas dentro y sin partir de ninguna imagen; `--comprobar`, en `scripts/check.sh`, falla si un archivo no es el que sale de ahí o si un icono del set se salta las reglas de arriba. Solo necesita Python y `rsvg-convert` (hecho con la 2.63.5).

Las dos son **la misma ola**: mismas curvas, mismo encuadre y mismo tamaño dentro del cuadrado. `--comprobar` mira a cada tamaño que no haya ni un punto fuera de la lisa y que, de las celdas que ella llena, el tramado deje sin punto muy pocas (del 2 al 6 %, casi todas en el fondo).

- **La ola de puntos**, de serie: la lisa, contada en una malla con el tramado y las tintas de la marea. Sus tres masas se distinguen por densidad y tinta: la cresta es lo más lleno y lleva la luz en el canto; la onda media, hilos que siguen la vuelta del tubo; el fondo, puntos pequeños y apagados. Donde una pasa por delante de otra, los puntos de detrás encogen: es la sombra de la lisa.
  - `ola-de-puntos/N.svg`, un dibujo por tamaño: a 16 y 32 un punto es un píxel; a 64, dos; a 128, cuatro; a 256, 26 puntos de lado; a 512 y 1024, 52. La celda mide siempre píxeles enteros.
  - `OlaDePuntos.icon`, por capas, para macOS 26 y posteriores, que lo dibuja a cualquier tamaño y le pone brillo, sombra y sus versiones oscura, teñida y transparente. 26 celdas, porque macOS da a la pieza 52, 104 y 208 píxeles. Bajo los puntos van las tres masas, muy apagadas: a 16 y 32 los unen.
- **La ola lisa**, la de siempre, redibujada con 28 curvas (el calco tenía 541 tramos): `ola-lisa.svg` y `OlaLisa.icon`.
- **`ola-marca.svg`**: la misma ola lisa en tres tonos de la tinta (espuma, agua y fondo), separados nueve unidades. Es la única excepción a «un solo tono»: es la marca, no un icono. Va siempre en pequeño; en grande está la ola viva.
- **Barra de menús**: `assets/ola-barra.png` y `@2x`, dibujadas aparte. Una sola tinta sin tonos, con un hueco de más de un píxel entre la espuma y el mar.
- Los `.icns` llevan los dibujos por tamaño, con la pieza de 824 sobre 1024, la esquina continua y la sombra de macOS. `scripts/bundle.sh` pone el nuestro en lugar del que `actool` saca encogiendo las capas.

Trampas comprobadas:

- En un `.icon`, un `<circle>` pequeño se ajusta al píxel y desaparece o se vuelve cuadrado: cada punto es un `<path>` con dos arcos.
- Sin decir su tinta para «dark», el blanco se cambia por el color del fondo.
- El degradado del fondo admite dos colores, ni uno más.
- Un `appiconset` con el mismo nombre que el `.icon` no se usa: los sistemas anteriores reciben las capas ya dibujadas por `actool`.
- `ic04` e `ic05` (16 y 32 sueltos) no se leen en PNG: van en ARGB.
- Escribir el icono en el paquete (`NSWorkspace setIcon`) lo cambia en el Finder y hace fallar `codesign --verify --strict`. Por eso el elegido solo se ve en el Dock y con la app abierta.

Hasta el 23-dic-2026 la de puntos era otra ola, a sangre y con el mar debajo, porque la marca dentro del círculo «flota y a 16 puntos queda pequeña». La persona pidió una sola forma, y la forma manda: a 16 puntos se lee igual que la lisa.

Descartado: el tubo visto de frente (precioso en grande; en pequeño es un aro) y el ancla de la primera versión.

## Decisiones

- Tono del agua 0,30: el trazo se separa de ella 2,7:1 o más, y ella del fondo 1,4:1, en las cinco identidades, claro y oscuro, a todos los niveles de transparencia y con el peor escritorio detrás. En los colores de estado sobre la ventana baja a 2,1:1: ahí la tinta misma parte de 3:1. Lo mide `theme.rs`. A 0,40 el agua pesaba más y se comía la silueta a 16 puntos. Lo apagado queda fuera de esta cuenta.
- Los puntos solo a partir de 32: a 16, 18 y 20 una misma trama no cae en píxeles enteros, y tan pocos puntos no se leen como agua.
- Peso 1,75 y no 1,5: a 16 puntos sobre fondo oscuro, 1,5 se queda flojo junto al texto.
- `fuente` es una fuente de agua y no unos nodos: la sección se llama así. Los nodos, `red`, quedan para la conexión y los pares.
- Tres escudos: `salud`, `dudoso` y `malware` se distinguen por lo que llevan dentro, no por el color. `pendiente` va vacío: aún no se sabe nada.
- `en-cola` es un reloj de arena; `reloj`, lo reciente. `falta` es la página discontinua; `parada`, un octógono; `enchufe`, un motor apagado; `disco-fuera`, un disco con un aspa encima.
- `bajando` y `compartiendo` comparten ola y cambian la flecha.
- `adultos` es un antifaz: ni letras ni números, que no se traducen, ni nada que incomode en la barra.
- `anime` es una cabeza de pelo en punta; con otra pantalla no se distinguía de `serie`.
- `comic` es una página de viñetas: el bocadillo de puntas parecía un sello.
- `todo` son cuatro formas distintas; cuatro iguales son la rejilla.
- `noche` es la luna de `tranquilo` con un triángulo de ver en el hueco: queda listo para esta noche. Sin él se confundía con el modo tranquilo, que es la luna sola.
- `privada-abierta` es ir sin la protección que se ha pedido: Tor no entra. El asa está girada hacia fuera, con una pata en el aire, para que a 16 no se confunda con `privada`; y va vacío: dentro no hay nada guardado. Siempre en el color de aviso.
- `campana` es avisar de lo nuevo, y lleno, que ya se avisa. `persona`, a quien se sigue o con quien se comparte. Antes todo eso llevaba la tele de `serie`.
- `avion` es enviar a otro aparato: el símbolo de AirDrop es una marca. `tele` es una pantalla con una flecha que sube por lo mismo: el triángulo de AirPlay también lo es.
- `repetir-una` es `repetir` con un punto en medio: un «1» se cierra a 16. `sin-fin`, un ocho tumbado, es que al acabar sigue con algo parecido. `pista-anterior` es `siguiente` en espejo.
- `asa` son seis puntos: de ahí se coge una fila para cambiarla de sitio.
- `compartir`, lleno, es estar en Compartir. En sus fichas, `persona` es con quién, `red`, por dónde va, y `mundo`, qué se ve desde fuera. Ni candados ni escudos: prometen más de lo que se puede saber.
- `favorito`, lleno, ya está puesto: se ve además de decirse. `estrella`, lo mismo: llenas, las que la persona ha dado. `temporizador` duerme lo que suena; la luna es el modo tranquilo.
- `mover` está en uso: el asistente lo enseña al proponer otra carpeta.
- Puntos sólidos de radio 1,05 dentro de un cuerpo: un anillo se cierra a 16.
- `pausar`, `seguir`, `quitar` y `volver` no llevan círculo: van en botones que ya dan la forma.
- `acercar` y `alejar` (`zoom-mas`, `zoom-menos`) son los dos que más se parecen, y a propósito.
- De los visores: `pagina`, `doble-pagina`, `tira-vertical` y `vineta` son los cuatro modos y se leen juntos; `vineta` lleva un punto en la que se mira. `comparar` es una foto partida por una raya que sobresale, que es lo que se mueve. `pase` es una pantalla con pie, para no confundirse con `video`. `recortar-margenes` son las escuadras de recorte de siempre y vale también para recortar una foto.
- `descarga-cubeta` y las otras piezas no se centran solas: van donde van en `descarga`.
- De lectura: `diccionario` es un tomo con una A, para no confundirlo con `libro`; `nota` tiene la esquina doblada abajo, y `documento`, arriba. `partir` es un renglón que da la vuelta. Los cuatro, con `imprimir`, son mandos de un visor: en línea limpia. `citar`, unas comillas de cierre, va junto a `copiar`: es copiar con el autor. `marcador` se llena cuando la página lleva señal. `traducir` son dos letras de dos escrituras, y va al lado del diccionario.
