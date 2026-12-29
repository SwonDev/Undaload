#!/usr/bin/env bash
# Pregunta de verdad a todas las fuentes, con tres búsquedas corrientes, y cuenta qué ha contestado cada una.
# Es voluntaria: sale a Internet y no forma parte de la puerta.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $# -gt 1 ]]; then
  echo "Uso: bash scripts/fuentes.sh [fuente]" >&2
  exit 2
fi
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}"
# Esta prueba voluntaria sale a Internet; las demás pruebas conservan el modo solo local.
export UNDALOAD_SOLO_LOCAL=0
if [[ $# -gt 0 ]]; then
  export UNDALOAD_FUENTE="$1"
else
  unset UNDALOAD_FUENTE
fi
cargo test -p undaload-ui --lib consultor::pruebas_en_vivo::todas_las_fuentes_en_tres_busquedas_reales \
  -- --ignored --nocapture
