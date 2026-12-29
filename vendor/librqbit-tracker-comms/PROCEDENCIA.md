# Procedencia

Copia de `crates/tracker_comms` de [BoltTorrent](https://github.com/Piwqust/BoltTorrent), revisión `c56d897d9bf1368feca68a61e661a6144fb66bae`, que parte de rqbit 9.1.0. Licencia Apache-2.0 (`LICENSE-APACHE`, `NOTICE`).

## Por qué hay una copia

El cliente de rastreadores UDP abría siempre su puerto en todas las interfaces, y no se podía cambiar desde fuera. Al desarrollar, cada compilación es un ejecutable nuevo y el cortafuegos de macOS preguntaba por él en la pantalla de quien usa el Mac.

## Cambios

- `UdpTrackerClient::new` recibe `on_loopback`: con él, el puerto se abre en `127.0.0.1`. La app publicada pasa `false` y todo sigue igual.
- La tarea que escucha a los rastreadores UDP no se lanza con `librqbit_core::spawn_utils`, que la despierta cada cinco segundos para una línea de traza.
- Un rastreador caído lo pregunta un torrent por todos (`src/shared_tracker.rs`, nuevo). Cada uno lo descubría y lo reintentaba por su cuenta: mil torrents con tres caídos eran tres mil reintentos, cada uno con su reloj y su petición. Al tercer fallo seguido, uno espera y prueba (a los 40 s, 80 s… y cada 10 minutos como mucho, como antes cada uno), los demás duermen sin reloj, y cuando contesta se anuncian todos repartidos en medio minuto. Los rastreadores que dicen que no a un torrent no cuentan como caídos; quien acaba de llegar y «preguntar ahora» no esperan a nadie. A uno que aún no ha contestado se le pregunta de ocho en ocho.
- `scrape` (`src/scrape.rs`, nuevo): cuántos tiene un rastreador de unos torrents, por HTTP (BEP 48) y por UDP (BEP 15), sin apuntarse en ellos.
- `UdpTrackerClient::new` recibe `only_answers`: cada rastreador tiene su propio puerto, conectado con él, y macOS tira lo que manden los demás. Así se pregunta sin abrir nada a la red ni que el cortafuegos diga nada. Se cierra al minuto y medio sin respuestas. Sin él, un puerto para todos, como en origen.

Está marcado con `Undaload:` en el código.
