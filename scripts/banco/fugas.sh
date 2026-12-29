#!/usr/bin/env bash
# Comprueba que con una interfaz o un proxy elegidos ninguna conexión, envío ni consulta de nombres, de los torrents, de la
# propia app o de Tor, sale por otra. No necesita permisos ni toca la red: ver las pruebas que lanza.
set -euo pipefail
cd "$(dirname "$0")/../.."
taller="$(mktemp -d "${TMPDIR:-/tmp}/undaload-fugas.XXXXXX")"
trap 'rm -rf "$taller"' EXIT
clang -dynamiclib -O2 -Wall -o "$taller/fugas.dylib" scripts/banco/fugas.c
programa() {
  cargo test -p "$1" --lib --no-run --message-format=json 2>/dev/null |
    python3 -I -c 'import json, sys
for l in sys.stdin:
    d = json.loads(l)
    if d.get("executable") and d["target"]["name"] == sys.argv[1]: print(d["executable"])' "${1//-/_}" | tail -n 1
}
# Con un proxy no hay interfaz que retenga lo que se escape: la caja lo corta, después de haberlo apuntado.
caja='(version 1)(allow default)(deny network-outbound)(allow network-outbound (remote ip "localhost:*"))'
encerrar=()
# Se carga solo en la prueba, no en cargo.
mirar() {
  local prueba
  prueba="$(programa "$1")"
  shift
  for una in "$@"; do
    rm -f "$taller/apuntes.txt"
    # `env` va dentro de la caja: macOS le quita la biblioteca a quien arranca con uno de sus programas.
    ${encerrar[@]+"${encerrar[@]}"} /usr/bin/env UNDALOAD_FUGAS="$taller/apuntes.txt" UNDALOAD_SOLO_LOCAL=1 \
      DYLD_INSERT_LIBRARIES="$taller/fugas.dylib" "$prueba" --exact "$una" --ignored --nocapture
  done
}
mirar undaload-engines rqbit::pruebas::con_una_interfaz_nada_sale_por_otra \
  salida::pruebas::con_una_interfaz_la_app_no_sale_por_otra \
  manager::carpetas::tests::una_carpeta_publica_no_sale_por_otra_interfaz
mirar undaload-sources tor_atado::tests::con_una_interfaz_tor_no_sale_por_otra
encerrar=(/usr/bin/sandbox-exec -p "$caja")
mirar undaload-engines pruebas::proxy::con_un_proxy_no_sale_nada_por_otro_sitio
mirar undaload-sources tor_atado::tests::con_un_proxy_tor_va_por_dentro_y_no_sale_por_otra
