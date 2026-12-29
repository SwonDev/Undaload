# Procedencia

Escrito para Undaload. No lleva código de [crypto-hash](https://github.com/malept/crypto-hash): solo sus nombres, los que usa el motor de torrents.

## Por qué

`crypto-hash` 0.3.4 no tiene quien la mantenga (RUSTSEC-2025-0060), y traía otras tres: `commoncrypto`, `commoncrypto-sys` y `hex` 0.3. La piden dos partes de BoltTorrent que se toman de su repositorio sin cambios (`librqbit-sha1-wrapper` y `librqbit-i2p-sam`), así que se cambia aquí, con `[patch.crates-io]`.

En el Mac solo llamaba a las sumas del sistema, CommonCrypto. Esto llama a las mismas, sin nada en medio.

## Cuándo se quita

Cuando BoltTorrent deje de pedirla en el Mac.
