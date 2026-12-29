#!/usr/bin/env bash
# Medidas de rendimiento en --release con undaload-headless y la batería de pruebas de carga. Acaba con la puerta del
# consumo: si se pasa de scripts/presupuesto.json, falla. Con «--version 0.67.0», apunta las cifras de esa versión.
set -euo pipefail

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
cd "$RAIZ"

export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$RAIZ/target}"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/undaload-medir.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT

echo "=== Compilando undaload-headless (--release con el visor) ==="
nice -n 10 cargo build --release -p undaload --bin undaload-headless --features visor

BIN="$CARGO_TARGET_DIR/release/undaload-headless"

for ESCENA in inicio carga-resultados carga-descargas carga-detalle; do
    echo ""
    echo "=== Escena: $ESCENA (1120x740 @2x, dark) ==="
    /usr/bin/time -l perl -e 'alarm 30; exec @ARGV' "$BIN" --scene "$ESCENA" --theme dark --snap "$TMP/${ESCENA}.png" --size 1120x740 --scale 2 --settle 2>&1 \
        | grep -E "rune:|real|maximum resident set size" || true
done

echo ""
echo "=== Pruebas de carga (--release) ==="
nice -n 10 cargo test --release -p undaload-ui --test rendimiento -- --nocapture

echo ""
echo "=== Presupuesto de consumo ==="
nice -n 10 "$RAIZ/scripts/presupuesto.py" "$BIN" "$@"
