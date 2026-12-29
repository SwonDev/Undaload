# El taller

Abre lo que viene de Internet para enseñarlo, en un proceso aparte. Es el mismo ejecutable relanzado con `--taller`, dentro de `undaload_sistema::caja`: sin red, sin las carpetas de la persona, sin temporales, sin escribir y sin lanzar nada. Los archivos le llegan **ya abiertos** por un enchufe Unix; de vuelta van píxeles en memoria compartida (`IOSurface`) y texto o datos por el enchufe.

## Usarlo

```rust
use undaload_engines::taller::{self, Lanzador, Limites, Pintar, Taller, Urgencia};

let taller = Taller::nuevo(Lanzador::este()?, Limites::default()); // no arranca hasta el primer encargo
let doc = taller::abrir(&taller, &ruta)?;                          // sin enlaces; se cierra al soltarlo
let indice = doc.indice().esperar()?;                              // clase, páginas y entradas
let lamina = doc.pintar(Pintar::entera(0, 1400, 2000), Urgencia::Ya).esperar()?;
```

- Pedir no espera nunca. `Espera::esperar` sí: hazlo en un hilo de fondo (`visor::avisar`). Acaba siempre.
- Soltar la `Espera`, o `cancelador().cancelar()`, deja de hacerlo.
- Un `Taller` por visor, y otro con `de_fondo: true` para miniaturas. Lo que tumbe a uno no toca al otro.
- `pagina` es el número de página de un PDF, el `numero` de la `Entrada` en un comprimido y cero en una imagen suelta.
- Pide el tamaño **exacto en píxeles** en que se va a ver, y la `zona` si solo se ve un trozo. No hace falta que quepa: lo que no se pueda sale como `Fallo::Demasiado`.
- `Lamina::superficie()` se pinta sin copiar (`undaload-ui`, `visor/lamina.rs`); `Lamina::rgba()` es una copia, para lo pequeño. Color: Display P3.
- `Fallo` ya es una frase para la persona («tiene contraseña»).

| Se lee | Con |
|---|---|
| JPEG, PNG, WebP, AVIF, HEIC, JPEG XL, GIF, APNG, TIFF, BMP, PSD aplanado, RAW | ImageIO |
| SVG | AppKit |
| PDF | CoreGraphics |
| ZIP, RAR 4 y 5, 7z, TAR (también gz, bz2 y xz) | libarchive de macOS |
| `ComicInfo.xml` | `quick-xml` |
| STL, OBJ, PLY, OFF, glTF, 3MF, 3DS, COLLADA, FBX, Blender, VRML, X3D, LightWave, MMD, MagicaVoxel | `undaload-lectura`, pintadas por software |
| DjVu | `djvu-rs`; se pide como un PDF |
| GPX, KML, KMZ, TCX, GeoJSON, Shapefile, DXF, DWG del 2000 al 2018 | `undaload-lectura`, que los dibuja en un SVG propio; el DWG lo lee `opendwg` |
| WMF, EMF | `wmf-core` y `emf-core`, que los pasan a SVG |
| PCX, QOI, XBM, XPM, WBMP, Netpbm, Sun, farbfeld, SVGZ, GIMP, Krita, OpenRaster, Aseprite, PICT, cursores | `undaload-lectura` |
| MOD, XM, S3M, IT, MPTM, STM, MTM, OKT, 669, UMX | `undaload-melodia`, con `xmrsplayer` |
| NSF, SPC, GBS, VGM, SID, AY, KSS, SAP, HES, YM, PSF | `undaload-melodia`, que imita los chips |
| MIDI, KAR | `undaload-melodia` lee la partitura y la toca el sintetizador de macOS con su banco |
| Word de 97 a 2003 | AppKit, como TextEdit |

No se leen: RAR 4 «sólido» y comprimidos con contraseña (se dice cuál de las dos cosas pasa).

## La música que va escrita

```rust
let cartel = doc.cartel("faro.nsf").esperar()?;                    // para qué es, juego, autor y pistas
let flac = File::create_new(&ruta)?;                               // en una carpeta de paso
let segundos = doc.tocar("faro.nsf", 0, flac, Urgencia::Ya).esperar()?;
```

Sale un FLAC con sus etiquetas y, en un karaoke, su letra con los tiempos: lo oye el reproductor como cualquier otro. Lo que no dice cuánto dura suena dos minutos y medio y se apaga; nada pasa de veinte minutos. Del MIDI, al sintetizador solo le llegan notas ya comprobadas, nunca el archivo.

## Lo que necesita al de al lado

Un glTF con sus puntos aparte (`.bin`), un OBJ con sus colores (`.mtl`) y una música de consola con sus sonidos (`.psflib`, `.gsflib`, `.2sflib`, `.ncsflib` o `.ssflib`; a veces, varios) se abren con `abrir_con(archivo, nombre, vecinos)`, hasta `VECINOS`. Quiénes son los vecinos lo decide `undaload_engines::taller`, por la extensión y dentro de la misma carpeta: **nunca** se abre la ruta que diga el archivo.

## Lo que no se sabe leer

```rust
let ficha = doc.que_lleva().esperar()?;   // siempre sale algo, también de lo dañado y de lo vacío
let lamina = doc.previa(1400).esperar()?; // la vista previa que dejó dentro el programa que lo hizo
let hecho = vista_previa(&lanzador, &archivo, "Clase.ppt")?; // un PDF, una imagen o un OBJ, ya abierto
```

`vista_previa` (`previa.rs`) es la única puerta que no pasa entera por nuestra caja: `qlmanage` pone la suya, que le quita la red, y macOS no deja poner dos. Se le da una copia a solas en una carpeta propia, con plazo y topes. Si deja una página web, otro proceso, ya en nuestra caja, la pasa a PDF con WebKit: sin guiones y con una regla que corta todo lo que no sea un archivo de esa carpeta. Una dirección (`Preview.url`) no se sigue. USD y Alembic los lee Model I/O, también en nuestra caja. Lo que sale es tan de fuera como lo que entró: se abre con un `Taller`.

Abre con `abrir_como(archivo, nombre)`: un OBJ, un GeoJSON o un 3MF no se distinguen de otros sin su nombre.

Si un lector se rinde (`panic!`), se acaba el proceso en el acto y se trata como cualquier otro que lo tumba.

## Límites

| Qué | Cuánto |
|---|---|
| Memoria | un sexto de la del Mac, entre 1,5 y 4 GB; se mira cada 100 ms desde la app, porque `setrlimit` no corta en macOS |
| Tiempo | 20 s por cosa; el triple la primera vez y seis veces más al guardar, medir o listar |
| Imagen | 1024 megapíxeles. Si no cabe en memoria se decodifica reducida |
| Lámina | 8192 de lado y 48 megapíxeles |
| Comprimido | 50.000 entradas; 512 MB cada una, midiendo lo que sale y no lo que dice |

Si el proceso muere, se hincha o se cuelga, se arranca otro con los mismos documentos. Lo que estaba haciendo se repite una vez, a solas; a la segunda, falla solo eso.

## Añadir un oficio

1. `src/oficio/<nombre>.rs`, con funciones que reciban `&File`, `&[u8]` o `&Pdf` y un `&Paro` (llama a `paro.seguir()?` en los bucles largos).
2. Una variante en `Que` (lo que se pide) y otra en `Obra` (lo que sale), en `mensajes.rs`. Lo que pese va en los bytes de detrás.
3. Su brazo en `Documento::hacer` (`oficio/documento.rs`) y su método en `Documento` de `taller.rs`.
4. Pruebas en `tests/taller.rs`, con el archivo bueno **y** con el roto, el hinchado y el que llama fuera.

Lo que ya hay para apoyarse, dentro de `Documento`:

- `archivo`: el archivo abierto; léelo por trozos con `read_at` (nunca con el cursor, que se comparte).
- `comprimido()?.leer(numero, Tope::Entero, paro)`: una entrada.
- `Documento::pintar_bytes(bytes, &Pintar, paro, presupuesto)`: una imagen que hayas sacado tú, por el mismo camino que las demás.
- `con_pdf(|pdf| …)`: el PDF abierto. `Pdf::suyo()` da el `CGPDFDocument`.
- Un archivo que no es nada de la tabla queda abierto como `Clase::Otro`.

## Probar

```sh
cargo test -p undaload-taller                          # todo
cargo test -p undaload-taller --test taller -- hostil  # solo el banco hostil
```

## Leer documentos

```rust
let leido = doc.lectura("Quijote.epub").esperar()?;              // libro, texto, hojas, JSON, subtítulos o ficha
let lamina = doc.lamina_de_libro("Quijote.epub", 3, Pintar::entera(0, 600, 900), Urgencia::Ya).esperar()?;
let datos = doc.datos_pdf().esperar()?;                          // título, autor e índice
let pagina = doc.pagina_pdf(0, Urgencia::Ya).esperar()?;         // texto, letra a letra con su sitio, y enlaces
doc.anotar_pdf(marcas, File::create_new("copia.pdf")?).esperar()?; // en una copia
```

Los formatos están en `undaload-lectura`; aquí solo se le da el archivo. Un PDF o un cómic con contraseña contesta `Fallo::ConClave` hasta que se le da con `clave`. En un comprimido vale para los ZIP, también con AES; con los 7z y los RAR libarchive no sabe, y `clave` contesta `Fallo::SinSoporte`. `tests/muestras/marea-clave.*` son nuestros, con la foto de `foto.jpg`, y su contraseña es «marea». Las pruebas, en `tests/oficios.rs`.

## Leer una enciclopedia

```rust
let Lectura::Enciclopedia(e) = doc.lectura("wikipedia.zim").esperar()? else { … }; // su ficha y su portada
let hay = doc.titulos("torre de her", 20).esperar()?;                              // por el principio del título
let articulo = doc.articulo(&hay[0].ruta, None).esperar()?;                         // un libro de un capítulo
let lamina = doc.lamina_de_articulo(&articulo.libro.recursos[0].nombre, Pintar::entera(0, 300, 450), Urgencia::Ya);
```

No se lee entera nunca: `undaload_lectura::zim` pide cada trozo por su sitio. `Fallo::NoEsta` es que ese artículo no va dentro. `tests/muestras/faros.zim` lo ha escrito la biblioteca de openZIM; con `UNDALOAD_ZIM=/carpeta` se prueban además los que haya en ella.

## Pasar un libro a otro formato

```rust
let destino = File::create_new("Quijote.mobi")?;                 // en una carpeta de paso
let bytes = doc.pasar_libro("Quijote.epub", Envase::Mobi, destino).esperar()?;
```

Lo escribe `undaload-lectura` (`escribir/`) desde lo ya leído. Las imágenes que el formato no admite salen en JPEG. De un PDF pasa lo que pone; si son fotos de páginas, `Fallo::Vacio`.
