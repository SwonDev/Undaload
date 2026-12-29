#!/usr/bin/env bash
# El embudo de la búsqueda: qué ha sido de cada fila desde que la fuente la manda hasta que se enseña,
# por categoría y por fuente, sobre las 61 búsquedas de la batería y otras 40 de todas las categorías.
#
#   scripts/embudo.sh              en vivo
#   scripts/embudo.sh CARPETA      graba lo que contestan las fuentes en CARPETA y, si ya está, lo repite
#   UNDALOAD_CASO=metr scripts/embudo.sh    solo las que contengan ese texto
#
# De las búsquedas para adultos no se graba nada y solo salen cifras.
set -euo pipefail
cd "$(dirname "$0")/.."

export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
if [[ $# -gt 0 ]]; then
  mkdir -p "$1"
  UNDALOAD_CINTA="$(cd "$1" && pwd)"
  export UNDALOAD_CINTA
fi

nice -n 10 cargo test -p undaload-ui --lib embudo_de_la_busqueda -- --ignored --nocapture
