# Procedencia

Copia de `vendor/librqbit-utp` de [BoltTorrent](https://github.com/Piwqust/BoltTorrent), revisión `c56d897d9bf1368feca68a61e661a6144fb66bae`: [librqbit-utp](https://github.com/ikatson/librqbit-utp) 0.7.0 con dos arreglos de después (commit `06e1c53`). Licencia Apache-2.0 (`LICENSE-APACHE`, `NOTICE`). Sin sus pruebas (`e2e_tests`, `test_util`, `stream_dispatch/tests`): se pasan en el original.

## Por qué hay una copia

Despertaba cada una de sus tareas cada cinco segundos para una línea de traza, y la del puerto está siempre: doce veces por minuto con la app sin hacer nada, cuando toda ella se despierta tres.

## Cambios

Marcados con `Undaload:` en el código.

- `src/spawn_utils.rs`: las tareas no se despiertan para decir que siguen.
- `src/congestion/cubic.rs`: sin un `use` que daba un aviso al compilar.

## Traído de después

- `a53ce9c6` de BoltTorrent, sin cambios: cuando un paquete no cabía en la red, sus bytes se saltaban y la otra parte cortaba. Pasaba con cualquier VPN.
