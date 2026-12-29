# Procedencia

Copia de `crates/peer_binary_protocol` de [BoltTorrent](https://github.com/Piwqust/BoltTorrent), revisión `c56d897d9bf1368feca68a61e661a6144fb66bae`, que parte de rqbit 9.1.0. Licencia Apache-2.0 (`LICENSE-APACHE`, `NOTICE`). Sin sus medidas (`benches`). La usa `vendor/librqbit`.

## Por qué hay una copia

Para presentar a dos que están detrás de su router (BEP 55) hace falta un mensaje que la biblioteca no conocía: no se podía anunciar, y al llegar uno, que no va en bencode, cortaba la conexión. Tampoco dejaba decir en el intercambio de direcciones quién admite presentaciones.

## Cambios

Marcados con `Undaload:` en el código.

- `src/extended/ut_holepunch.rs` (nuevo): el mensaje `ut_holepunch`. Se escribe siempre con el código de error, a cero si no lo hay, que es lo que entienden todos los programas, y se lee con él o sin él. Uno mal formado se pasa por alto.
- `src/extended/mod.rs`, `src/lib.rs`: su número en el saludo (`ut_holepunch`).
- `src/extended/ut_pex.rs`: `from_addrs` recibe lo que se dice de cada dirección (`added.f`): si se habla con ella por uTP y si admite presentaciones.
