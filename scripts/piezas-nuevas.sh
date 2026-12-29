#!/usr/bin/env bash
# Los programas ajenos que lleva Undaload, al día: busca lo que han sacado sus autores, lo prueba en este Mac, enseña
# una línea por programa y, si se dice que sí, firma la lista y la sube. Los Mac con Undaload la recogen en un día.
#
#   scripts/piezas-nuevas.sh                         # buscar, probar, preguntar y publicar
#   scripts/piezas-nuevas.sh --primera               # una vez, al estrenar: lo que ya lleva la app, sin buscar ni probar
#   scripts/piezas-nuevas.sh --ya deno               # sin esperar los tres días
#   scripts/piezas-nuevas.sh --retirar deno 2.9.11   # una ha salido mala: quien la tenga vuelve a la buena
#   scripts/piezas-nuevas.sh --vigilar               # solo preparar y avisar, sin preguntar nada
#   scripts/piezas-nuevas.sh --crear-clave           # una vez: la clave de la lista, en el Llavero de este Mac
#   scripts/piezas-nuevas.sh --crear-clave reserva   # en otro Mac: la que valdrá si se pierde la primera
#
# Para probar el motor del asistente carga su modelo: mejor sin mucho más abierto.
set -euo pipefail
cd "$(dirname "$0")/.."
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}" CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
base="${CARGO_TARGET_DIR:-$PWD/target}"
carpeta=publicado/piezas
claves=crates/undaload-piezas/src/claves.txt
repositorio=$(sed -n 's/^pub const REPOSITORIO: &str = "\(.*\)";/\1/p' crates/undaload-actualizar/src/origen.rs)

no() { printf 'piezas-nuevas.sh: %s\n' "$*" >&2; exit 1; }

cargo build -q --release -p undaload-publicar
publicar="$base/release/undaload-publicar"
mkdir -p "$carpeta"

vigilar=0
case "${1:-}" in
  --crear-clave) exec "$(scripts/herramienta.sh "$publicar")" piezas crear-clave "${2:-principal}" "$claves" ;;
  --retirar) "$publicar" piezas retirar "$carpeta" "${2:?falta el programa}" "${3:?falta la versión}" ;;
  --primera) "$publicar" piezas primera "$carpeta" ;;
  --vigilar) vigilar=1; "$publicar" piezas preparar "$carpeta" ;;
  *) "$publicar" piezas preparar "$carpeta" "$@" ;;
esac
# Lo que va dentro de la app no se cambia con la lista: pide una versión nueva.
if [[ $vigilar -eq 1 ]] && ! scripts/avisos.sh >"$carpeta/dentro.txt" 2>&1; then
  { printf 'Dentro de la app hay algo con un aviso de seguridad, o no se ha podido mirar:\n'; grep -E '^(error|avisos\.sh)' "$carpeta/dentro.txt" || true; } >>"$carpeta/avisos.txt"
fi
# Lo que hay que mirar a mano se avisa una vez, haya o no algo que publicar.
if [[ $vigilar -eq 1 && -s "$carpeta/avisos.txt" ]] && ! cmp -s "$carpeta/avisos.txt" "$carpeta/avisados.txt"; then
  osascript -e 'display notification "Lo dice publicado/piezas/avisos.txt" with title "Undaload" subtitle "Hay una pieza que mirar a mano"'
  cp "$carpeta/avisos.txt" "$carpeta/avisados.txt"
fi
[[ -f "$carpeta/nueva/lista.json" ]] || exit 0

if [[ $vigilar -eq 1 ]]; then
  que="Hay versiones nuevas que aprobar"
  grep -q SEGURIDAD "$carpeta/nueva/resumen.txt" && que="Hay un arreglo de seguridad que aprobar"
  osascript -e "display notification \"Abre la Terminal y ejecuta scripts/piezas-nuevas.sh\" with title \"Undaload\" subtitle \"$que\""
  exit
fi

[[ -n "$repositorio" ]] || no "falta el repositorio en crates/undaload-actualizar/src/origen.rs"
command -v gh >/dev/null || no "falta gh, la orden de GitHub"
printf '\n¿Lo publico? Los Mac con Undaload lo recogerán solos. Escribe sí: '
read -r dicho
case "$dicho" in
  sí|Sí|SÍ|si|Si|SI) ;;
  *) no "no se ha publicado nada" ;;
esac
"$(scripts/herramienta.sh "$publicar")" piezas firmar "$carpeta"
# No es una versión de la app: `latest` tiene que seguir señalando a la última.
gh release view piezas --repo "$repositorio" >/dev/null 2>&1 ||
  gh release create piezas --repo "$repositorio" --prerelease --latest=false --title "Programas que usa Undaload" \
    --notes "La lista firmada de los programas ajenos que Undaload mantiene al día."
gh release upload piezas "$carpeta/nueva/piezas.txt" --repo "$repositorio" --clobber
mv "$carpeta/nueva/lista.json" "$carpeta/lista.json"
rm -rf "$carpeta/nueva"
printf 'Publicado.\n'
