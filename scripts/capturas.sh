#!/usr/bin/env bash
# Captura todas las escenas sin abrir ventana, sin datos del usuario y sin red.
#
#   scripts/capturas.sh SALIDA [escena...]     # sin escenas, todas; claro y oscuro, ancho y estrecho
#   UNDALOAD_NAVEGADOR=1 scripts/capturas.sh SALIDA     # lo mismo con las del navegador
set -euo pipefail
cd "$(dirname "$0")/.."
salida="${1:?carpeta de salida}"; shift
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}" CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
cargo build -q -p undaload --bin undaload-headless
bin="${CARGO_TARGET_DIR:-target}/debug/undaload-headless"
mkdir -p "$salida"
escenas=crates/undaload-ui/src/escenas.rs
[[ -z "${UNDALOAD_NAVEGADOR:-}" ]] || escenas=crates/undaload-ui/src/navegador/escenas.rs
# shellcheck disable=SC2046  # un nombre por palabra
[[ $# -gt 0 ]] || set -- $(sed -n 's/^    ("\([a-z0-9-]*\)", .*/\1/p' "$escenas")
for escena in "$@"; do
  for tema in dark light; do
    for medida in 1120x740 390x844; do printf '%s %s %s\0' "$escena" "$tema" "$medida"; done
  done
done | xargs -0 -P 4 -I{} bash -c 'read -r e t m <<<"{}"; "$0" --snap "$1/$e-$t-${m%%x*}.png" --scene "$e" --theme "$t" --size "$m" --settle >/dev/null 2>"$1/error-$e.txt" && rm -f "$1/error-$e.txt"' "$bin" "$salida"
