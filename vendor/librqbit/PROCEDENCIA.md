# Procedencia

Copia de `crates/librqbit` de [BoltTorrent](https://github.com/Piwqust/BoltTorrent), revisión `c56d897d9bf1368feca68a61e661a6144fb66bae`, que parte de rqbit 9.1.0. Licencia Apache-2.0 (`LICENSE-APACHE`, `NOTICE`).

Sus dependencias propias (`librqbit-core`, `dht`, `i2p_sam`…) se toman por git de esa misma revisión, sin cambios y también Apache-2.0. `tracker_comms`, `peer_binary_protocol` y `librqbit-utp` tienen su propia copia en `vendor/`, cada una con su `PROCEDENCIA.md`. Los crates `bolttorrent*` son GPL-3.0: ni se copian ni se enlazan.

## Por qué hay una copia

Estas cosas no se podían arreglar desde fuera:

- **Nombres de archivo.** La variante lee los campos `*.utf-8` del torrent y rqbit 9.1.0 no los leía. Al reabrir una sesión de entonces, los archivos con otro nombre en esos campos no se encontraban y se bajaban otra vez.
- **Semillas web.** Las pedía con su propio cliente HTTP, sin comprobar la dirección: un torrent podía hacer que se llamara a equipos de la red de casa. Con VPN no las usaba.
- **Magnets con rastreadores.** Los buscaba solo en sus rastreadores, sin DHT. Con ellos caídos no encontraba a nadie. rqbit pregunta a los dos.
- **Rastreadores.** Los elige quien creó el torrent, y se contactaban fuera cual fuera su dirección: con `http://192.168.1.1/…` hacía que se llamara al router. Ni el cliente HTTP ni las IP escritas en `udp://` se pueden filtrar desde las opciones.
- **Compartir torrents v2.** Un cliente con libtorrent, como qBittorrent, pide el final de cada archivo de un v2 sin el relleno que lo sigue. La variante lo tomaba por una petición errónea y cortaba la conexión.
- **Quitar un archivo.** No había forma de decirle que unas piezas ya no están sin comprobar de nuevo el torrent entero.
- **Renombrar por dentro.** El nombre de cada archivo en el disco salía siempre de los metadatos.
- **Archivos abiertos.** Tenía abiertos a la vez todos los de todos los torrents. macOS da 256 a una app: un torrent de 3.000 archivos no se podía ni añadir.
- **Peticiones por delante.** Pedía 2 MiB a cada persona fuera cual fuera la distancia: con 100 ms de ida y vuelta, 20 MB/s como mucho.
- **Volver tras un corte.** A quien venía dando datos se le llamaba otra vez pasados 10 o 20 s, como a quien nunca contestó. También si el corte llega antes de tener comprobado su primer trozo.
- **Archivos de la persona.** Lo que comparte suyo se abría para escribir: al abrir la app se recortaba o alargaba un original que hubiera cambiado, y se bajaba encima la versión de antes.
- **Archivos que ha tocado la persona.** Con algo ya terminado, al abrir la app, al comprobar y al recuperarse de un error dejaba en el disco lo que dice el torrent: recortaba lo que había crecido, creaba lo que faltaba y bajaba encima lo que había cambiado.
- **Gente en la red de casa.** Llamaba a cualquier dirección que dieran un rastreador, la DHT, otra persona o un magnet, también a la del router o a la de otro programa del Mac.
- **Rastreadores con VPN.** El filtro de direcciones y la salida por una interfaz no se podían usar a la vez.
- **Única semilla.** Con el reparto de pieza en pieza, a quien solo quería unos archivos se le ofrecía una que no pedía nunca, y se quedaba parado.
- **Recibir muy deprisa de una sola persona.** Leer, descifrar, escribir y comprobar iban en fila en la misma tarea, con varios viajes al sistema por cada bloque de 16 KiB.
- **Llenar la línea.** Subiendo a tope, cualquier otro programa de la casa esperaba más de un segundo.
- **Abrir con muchos torrents.** Al abrir la sesión volvía a escribir la lista entera, esperando al disco, por cada torrent que tenía: con mil, más de diez segundos.
- **Muchos torrents a la vez.** Cada vez que se pedía un torrent por su huella se recorrían todos, y cada conexión cifrada que entraba calculaba además la huella de cada uno, también la de quien pregunta por algo que no hay.
- **Quien no tiene puertos abiertos.** Dos que están detrás de su router no podían hablar. No conocía las presentaciones (BEP 55), en el saludo no decía su puerto (sin él, libtorrent no habla a nadie de quien le llama) y, si dos se llamaban a la vez, cada uno colgaba la llamada del otro y se quedaban sin ninguna.

## Cambios

Marcados con `Undaload:` en el código.

| Archivo | Cambio |
|---|---|
| `src/session_persistence/` | Se guarda con qué reglas se leyeron los nombres (`name_rules`). Sin ese dato, la entrada es de 9.1.0 y se usan las de entonces |
| `src/torrent_state/live/webseed.rs`, `src/session.rs`, `src/lib.rs` | `WebSeedTransport`: las peticiones las hace quien usa la biblioteca; sin él no se usan semillas web. Máximo de ocho por torrent y de 128 MiB en memoria entre todos. Si el servidor no entiende de rangos, se descarta lo anterior hasta 32 MiB |
| `src/session_persistence/json.rs`, `src/lib.rs` | `session.json` y los `.torrent` se escriben al lado, se espera al disco y se cambian de una vez; se conserva la lista de antes del último cambio en `session.previous` (`SESSION_PREVIOUS`) |
| `src/torrent_state/live/superseed.rs`, `live/mod.rs`, `live/peer/mod.rs` | Única semilla: a los dos primeros se les dice todo, a quien no pide lo que se le ofrece también (solo quiere unos archivos y en origen se quedaba esperando para siempre), y se apaga sola cuando hay otra copia entera |
| `src/session_persistence/` | Lo que ya consta en el disco como está no se vuelve a escribir, y quien espera a que se escriba la lista se encuentra lo suyo escrito con lo de los demás |
| `src/courtesy.rs` (nuevo), `src/stream_connect.rs`, `src/listen.rs` | `courtesy::give_way`: en macOS cada conexión TCP se aparta ante los demás programas (LEDBAT del sistema) mientras su retardo dice que hay cola, y solo si sobre todo envía: al recibir de lejos esa forma casi se para, y de eso se ocupa `undaload-engines/src/linea.rs`. Sin llamarla, como en origen |
| `src/spawn_utils.rs` | Cada bloque se lee y se escribe en el sitio mientras el disco conteste enseguida; si uno tarda, durante medio segundo se le dan hilos aparte, como en origen siempre |
| `src/mse.rs`, `src/read_buf.rs` | El RC4 va de ocho en ocho bytes, y a quien llena el búfer de lectura (32 KiB) se le da uno de 128, a 32 personas como mucho a la vez |
| `src/peer_connection.rs` | Las peticiones que ya esperan salen en un solo envío, y se cede el paso cada ocho bloques en vez de con cada uno |
| `src/torrent_state/live/mod.rs` | Las piezas de 256 KiB o más se releen y se comprueban en un hilo aparte, una a la vez por persona: mientras, su conexión sigue recibiendo |
| `src/session.rs` | `magnets_ask_dht` |
| `src/session.rs`, `src/torrent_state/live/i2p_pex.rs` | `disable_pex`: no se intercambian direcciones con nadie, ni dándolas ni escuchándolas |
| `src/tracker_filter.rs` (nuevo), `src/session.rs`, `src/lib.rs` | `refused_tracker_ip`: no se contacta con rastreadores en las direcciones que rechace quien usa la biblioteca, tampoco tras resolver su nombre o seguir una redirección. Sin él, como en origen |
| `src/session.rs` | `udp_on_loopback`: al desarrollar, los puertos UDP de los rastreadores y de la DHT se abren solo en `127.0.0.1`. Necesita la copia de `vendor/librqbit-tracker-comms` |
| `src/session.rs` | `udp_only_answers`: a los rastreadores UDP se les pregunta sin abrir un puerto a la red. Necesita la copia de `vendor/librqbit-tracker-comms` |
| `src/create_torrent_file.rs` | `ignore_names`: al crear un torrent se dejan fuera los archivos con esos nombres (`.DS_Store`). En uno v2 no se pueden quitar después: van en su árbol |
| `src/torrent_state/live/mod.rs`, `upload_integrity.rs` | Se sirven trozos más cortos que el bloque, con su prueba |
| `src/torrent_state/mod.rs`, `src/chunk_tracker.rs`, `src/bitv.rs`, `src/storage/` | `set_have_pieces` y `reopen_file`: con el torrent en pausa, cambia qué piezas se tienen, espera a que conste en el disco y abre de nuevo un archivo sustituido |
| `src/session.rs`, `src/torrent_state/mod.rs`, `src/session_persistence/` | `AddTorrentOptions::renames`: nombre en disco por número de archivo, guardado en `session.json`. Solo cambia `file_infos`; la huella, el diccionario `info` y las direcciones de las semillas web no. Rechaza rutas que salgan de la carpeta o choquen |
| `src/session.rs` | Con un proxy no se pregunta a los rastreadores UDP: el anuncio y la pregunta por su nombre irían por fuera |
| `src/limits.rs` | Cambiar un límite no regala un segundo de tráfico, quien esperaba sigue con el nuevo, y poner el mismo no hace nada: Undaload lo reparte entre motores y lo cambia a menudo |
| `src/storage/filesystem/` | Los archivos se abren al usarlos y se cierran los que llevan más tiempo sin uso (`fd_pool.rs`, nuevo). El tope es la cuarta parte de lo que deje el sistema al proceso, entre 16 y 4096. Reabrir uno nunca lo crea. Al que ya mide lo suyo no se le vuelve a poner el largo: cambiaba su fecha en cada arranque, y por ella se sabe si hay que analizarlo otra vez. `close_idle_files` cierra los que se digan y nadie esté usando: sin eso macOS no deja expulsar un disco con un torrent, ni en pausa |
| `src/torrent_state/live/request_window.rs` (nuevo), `src/torrent_state/live/mod.rs`, `src/peer_connection.rs` | Sin `max_request_window`, cada conexión pide lo que recibe en dos segundos (medio si alguien está viendo el torrent), entre 8 y 2000 trozos, y no más de lo que la otra parte dice admitir (`reqq`) |
| `src/torrent_state/mod.rs` | `has_streams`: si alguien está leyendo el torrent mientras baja |
| `src/torrent_state/live/peer/stats/atomic.rs`, `src/torrent_state/live/mod.rs` | `next_retry`: a quien había dado piezas buenas se le llama tras 1, 2, 4 y 8 s, y después como en origen. A quien mandaba lo pedido y aún no se le había comprobado ninguna, también, una sola vez hasta que dé una buena; si alguna suya sale mal, no |
| `src/bound_net.rs`, `src/session.rs` | `refused_tracker_ip` vale también con `bind_device_name`: nombres, direcciones escritas y redirecciones |
| `src/session.rs`, `src/torrent_state/`, `src/storage/readonly.rs`, `src/storage/filesystem/opened_file.rs` | `own_files` (`FileGuard`): `only_read`, preguntado en cada alta con los archivos elegidos y lo que mide cada uno, dice cuáles solo se leen: los de la persona y los que ha cambiado. `was_complete`: lo que estuvo entero y ya no lo está se para con un error en vez de bajarse otra vez. Los de solo lectura se abren al usarlos, como los demás. `only_reads()` dice cuáles son |
| `src/storage/filesystem/fs.rs` | A un archivo más largo de lo que dice el torrent no se le quita nada |
| `src/local_peers.rs` (nuevo), `src/stream_connect.rs`, `src/session.rs`, `src/torrent_state/live/mod.rs` | `refused_peer_ip`: con las direcciones que rechace quien usa la biblioteca no se habla, ni llamando (TCP, uTP y al pedir los metadatos de un magnet) ni contestando, salvo que las haya encontrado el descubrimiento en la red local. Sin él, como en origen |
| `src/session_stats/mod.rs`, `src/session.rs`, `src/choker.rs` | Sin torrents vivos la sesión no se despierta: no se calcula cada segundo la velocidad de toda la sesión, que Undaload no usa y ahora sale a cero, y las rondas de turnos de subida esperan a que haya con quién |
| `src/spawn_utils.rs` y quienes lanzan tareas | `spawn` y `spawn_with_cancel` propios: los de `librqbit_core` despiertan cada tarea, también la de cada par, cada cinco segundos para una línea de traza |
| `src/i2p.rs` | Con I2P apagado, un torrent que solo tiene rastreadores `.i2p` espera; en origen pasaba a buscar por la red normal y se anunciaba en la DHT |
| `src/introductions.rs` (nuevo), `src/torrent_state/live/introductions.rs` (nuevo), `src/session.rs`, `src/torrent_state/live/`, `src/peer_connection.rs` | `introductions`: BEP 55 en sus dos papeles, con límites por minuto, a la vez, por quien lo pide y por destino. No se usa con proxy, con `disable_pex`, en torrents privados ni con quien va por I2P. En el intercambio de direcciones se cuenta también a quien nos llamó por uTP y admite presentaciones, con la dirección que se le ve. `PeerStats::introduced` y `PeerCounters::incoming_tcp_connections` |
| `src/stream_connect.rs`, `src/session.rs` | Con `introductions`, el uTP es solo para eso: se llama por él a quien nos presentan, y a tres por torrent que puedan presentarnos (seis, contando a los que resultan no saber) mientras nadie haya llegado por TCP en la última media hora. Se aceptan ocho llamadas uTP sin presentación a la vez; las demás no obtienen respuesta y prueban por TCP |
| `src/session.rs` | Con `introductions`, una conexión uTP callada aguanta 180 s. `librqbit-utp` la corta a los diez de recibir algo aunque no se le deba respuesta |
| `src/torrent_state/live/peer/mod.rs`, `src/torrent_state/live/mod.rs` | `gives_way`: de dos llamadas que se cruzan se queda la de quien tenga el identificador mayor, como en libtorrent, y la nuestra cede si aún no ha contestado nadie. Quien hacía la otra se va sin tocar nada (`Outgoing::replaced`) |
| `src/peer_connection.rs` | Por uTP se da señal de vida cada 25 s: muchos routers olvidan a los 30 |
| `src/session.rs` | `by_hash`, `by_alt_hash` y `by_req2`: el torrent de una huella y el de una conexión cifrada se buscan sin recorrer los demás. De BoltTorrent 2.8 (`bdc3d130`, `34767b1e`), también Apache-2.0 |
| `src/file_ops.rs` | `HASH_STEP`: una pieza se lee para comprobarla de mega en mega y no de 64 en 64 KiB, con una memoria que se vuelve a usar. En un disco que gira cada lectura es un viaje del brazo. De BoltTorrent 2.8 (`e711b5fb`) |
| `src/session_persistence/json.rs`, `src/session.rs` | `next_id`: cada torrent que se añade recibe un número que no se repite. Antes, dos añadidos a la vez podían recibir el mismo: el segundo no se añadía y se contestaba que ya estaba, dando el otro. De rqbit, después de la 9.1.0 (`582a0d9`) |
| `src/torrent_state/live/speed.rs` (nuevo), `src/session_stats/mod.rs`, `src/session.rs`, `src/torrent_state/live/mod.rs`, `src/torrent_state/mod.rs` | La velocidad de todos los torrents la mide una sola tarea, que duerme si no hay ninguno y mira más despacio si ninguno se mueve; en origen, cada uno despertaba al Mac diez veces por segundo. De BoltTorrent 2.8 (`de178477`) |
| `src/torrent_state/live/peers/mod.rs`, `src/torrent_state/live/mod.rs` | `no_peers_yet` y `nobody_is_connected`: al que no tiene a nadie no se le recorre la lista de gente. De BoltTorrent 2.8 (`dbb25670`) |
| `src/session_persistence/mapped.rs` (nuevo), `src/session_persistence/json.rs` | El `.torrent` de cada uno de la lista se lee del disco donde está, sin copia en memoria: casi todo son huellas de piezas que nadie pide cuando está entero |
| `src/chunk_tracker.rs` | Los trozos escritos se apuntan solo de las piezas a medias. En origen era un bit por trozo de todo el torrent, 80 KB en uno de 10 GB, también con todo ya en su sitio |
| `src/torrent_state/live/mod.rs`, `src/torrent_state/live/webseed.rs` | `PieceLocks`: 64 cerrojos entre todas las piezas y no uno de cada una. El aviso de pieza nueva y el reparto de subidas se preparan cuando llega el primero que los necesita |
| `src/bitv.rs` | Lo que guarda en el disco qué piezas hay empieza con el primer cambio: en reposo no hay ni tarea ni cola |
| `src/torrent_state/streaming.rs` | La lista de quienes ven el torrent va en 2 partes y no en cuatro por procesador, que eran 10 KB de cada torrent |
| `src/tests/` | Las pruebas de semillas web indican su `WebSeedTransport`, y la del intercambio de direcciones, sus marcas |
| `src/magnet_progress.rs` (nuevo), `src/session.rs`, `src/dht_utils.rs`, `src/lib.rs` | `AddTorrentOptions::magnet_progress`: cómo va la búsqueda de lo que trae un magnet. En origen no se sabía nada hasta el final: ni qué rastreadores contestaban ni si había gente que no lo hacía |
| `src/session.rs`, `src/lib.rs` | `Session::scrape`: cuánta gente conoce un rastreador de unos torrents, sin entrar en ellos. Sale por donde los anuncios. Necesita la copia de `vendor/librqbit-tracker-comms` |
| `Cargo.toml` | Versiones y revisiones escritas, porque no está en el espacio de trabajo de origen |
| `rustfmt.toml` | Sin formatear, para poder compararlo con el original |

## Arreglos de seguridad de rqbit

Los tres de la 9.1.0 están en esta copia y en la revisión de la que salen sus dependencias. Comprobado con el código el 27-12-2026:

| Arreglo | Qué hacía otra persona | Dónde está |
|---|---|---|
| `eb96f1c` | Tirar la app con listas dentro de listas | `librqbit-bencode`, `DEFAULT_MAX_DEPTH` |
| `f1849ca` | Tirar su conexión pidiendo un trozo de los metadatos que no hay | `src/torrent_state/live/mod.rs`, `send_metadata_piece` |
| `513adb5` | Dejar a la app sin atender a quien llama | `src/session.rs`, el `else` de quien escucha |

`lo_que_mandan_otros_no_tira_el_motor` prueba los dos primeros.

## Actualizar

1. Cambia la revisión aquí, en las otras tres copias, en `Cargo.toml` y en `[patch.crates-io]` del `Cargo.toml` raíz: todas iguales.
2. Copia `crates/librqbit/src` y vuelve a aplicar los cambios de la tabla.
3. Pasa las pruebas de origen con estos cambios (`cargo test -p librqbit --lib` en una copia de BoltTorrent) y las de Undaload. `una_sesion_de_librqbit_9_1_0_se_abre_como_estaba` protege las sesiones guardadas.

## Traído de después

Arreglos de BoltTorrent posteriores a esa revisión, sin cambios:

- `af95412d`: tres sitios que podían cerrar el motor con un torrent sin archivos, un nombre que no es UTF-8 o un trozo enorme.
- `fbd76ba8`: el nombre del programa de otra persona es una línea de texto corriente. Podía traer saltos de línea y marcas que dan la vuelta al texto.
