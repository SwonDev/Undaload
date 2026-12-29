#!/usr/bin/env bash
# Pasa todas las fuentes en vivo y dice en una tabla cuál da, cuál no y desde cuándo. Para antes de cada versión.
# Tarda unos minutos: a cada una se le pregunta con calma. Ver crates/undaload-ui/src/consultor/vigilancia.rs.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $# -gt 1 || "${1:-}" == -* ]]; then
  echo "Uso: bash scripts/vigilar-fuentes.sh [fuente,otra]   (por su identificador: kiwix, nasa…)" >&2
  exit 2
fi
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}"
export UNDALOAD_SOLO_LOCAL=0
UNDALOAD_HOY="$(date +%F)"
export UNDALOAD_HOY
# Desde cuándo está cada una como está; no guarda qué se busca.
export UNDALOAD_VIGILANCIA="${UNDALOAD_VIGILANCIA:-$PWD/target/vigilancia-fuentes.tsv}"
if [[ $# -gt 0 ]]; then export UNDALOAD_FUENTE="$1"; else unset UNDALOAD_FUENTE; fi
cargo test -p undaload-ui --lib consultor::vigilancia::en_vivo_vigilar_las_fuentes -- --ignored --nocapture
