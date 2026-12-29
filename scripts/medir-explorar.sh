#!/usr/bin/env bash
# Lo que cuesta cada fotograma de «Explorar» con 10.000 modelos, en --release y sin abrir ninguna ventana.
#
#   scripts/medir-explorar.sh            # falla si la media pasa de 8,3 ms, lo que da para 120 por segundo
#
# Cinco pasadas; de cada recorrido vale la de en medio. «Procesador» es lo que trabaja el hilo de la interfaz y
# casi no depende de lo que hagan los demás; «reloj» sí, así que con el Mac ocupado avisa y no falla.
# Eso es preparar el fotograma. Al final, lo mismo hasta tenerlo pintado y leído, con las demás pantallas para
# comparar: leerlo no lo hace la app, así que esa cifra solo vale frente a las otras.
set -euo pipefail
cd "$(dirname "$0")/.."

export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}"
export UNDALOAD_SOLO_LOCAL=1
carga="$(sysctl -n vm.loadavg | awk '{print int($2)}')"
nucleos="$(sysctl -n hw.perflevel0.logicalcpu)"

salida="$(mktemp "${TMPDIR:-/tmp}/undaload-explorar.XXXXXX")"
trap 'rm -f "$salida"' EXIT
cargo test --release -p undaload-ui --lib --no-run
for _ in 1 2 3 4 5; do
  cargo test --release -p undaload-ui --lib medir_el_muro -- --ignored --nocapture 2>/dev/null \
    | grep '^MEDIDA' >> "$salida"
done

LIBRE=$((carga < nucleos / 2)) CARGA="$carga" python3 - "$salida" <<'PY'
import os, statistics, sys
from collections import defaultdict

TOPE = 8.3
casos = defaultdict(list)
for linea in open(sys.argv[1], encoding="utf-8"):
    _, como, *cifras = linea.rstrip("\n").split("\t")
    casos[como].append([float(c) for c in cifras])
print(f"{'':24}{'procesador':>12}{'reloj':>9}{'p95':>8}{'peor':>8}   ms por fotograma")
mal = False
for como, pasadas in casos.items():
    cpu, media, p95, peor = (statistics.median(c) for c in zip(*pasadas))
    mal |= cpu > TOPE or os.environ["LIBRE"] == "1" and media > TOPE
    print(f"{como:24}{cpu:12.2f}{media:9.2f}{p95:8.2f}{peor:8.2f}")
if os.environ["LIBRE"] != "1":
    print(f"El Mac está ocupado (carga {os.environ['CARGA']}): el reloj no vale; repítelo con él libre.")
sys.exit(mal)
PY

echo
cargo test --release -p undaload-ui --test coste_del_vidrio -- --ignored --nocapture 2>/dev/null \
  | grep -E 'px,|CPU|portada|descargas|explorar'
