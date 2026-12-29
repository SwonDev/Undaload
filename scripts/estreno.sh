#!/usr/bin/env bash
# Comprueba el estreno de Undaload.app en un entorno limpio (sin Homebrew, sin datos del usuario
# y sin quitar el foco a ninguna ventana).
#
#   scripts/estreno.sh                  # empaqueta sin instalar y prueba el arranque limpio
#   scripts/estreno.sh --sin-compilar   # usa target/bundle/Undaload.app ya construido
#   scripts/estreno.sh --segundos 8     # tiempo de observación tras arrancar (por defecto 6)
set -euo pipefail

RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
cd "$RAIZ"

export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$RAIZ/target}"

compilar=1
segundos=6
while [[ $# -gt 0 ]]; do
  case "$1" in
    --sin-compilar) compilar=0; shift ;;
    --segundos)
      segundos="${2:?falta el número de segundos}"
      shift 2
      ;;
    *) printf 'estreno.sh: argumento desconocido: %s\n' "$1" >&2; exit 2 ;;
  esac
done

if [[ "$compilar" -eq 1 ]]; then
  echo "=== Empaquetando Undaload.app (sin instalar) ==="
  ./scripts/bundle.sh
fi

APP="$RAIZ/target/bundle/Undaload.app"
BIN="$APP/Contents/MacOS/undaload"
PLIST="$APP/Contents/Info.plist"
if [[ ! -x "$BIN" ]]; then
  printf 'estreno.sh: falta el binario %s\n' "$BIN" >&2
  exit 1
fi

echo ""
echo "=== Firma y bibliotecas del paquete ==="
codesign --verify --deep --strict "$APP"
echo "firma: OK"
ajenas=$(otool -L "$BIN" | tail -n +2 | awk '{print $1}' | grep -vE '^(/System/|/usr/lib/|@rpath/libswift)' || true)
if [[ -n "$ajenas" ]]; then
  printf 'estreno.sh: bibliotecas no del sistema:\n%s\n' "$ajenas" >&2
  exit 1
fi
echo "otool -L: solo marcos y bibliotecas del sistema"
otool -l "$BIN" | grep -A4 -E "LC_BUILD_VERSION|LC_VERSION_MIN" | head -n 6

echo ""
echo "=== Info.plist de estreno ==="
for clave in LSMinimumSystemVersion CFBundleDevelopmentRegion CFBundleLocalizations:0 NSAppTransportSecurity:NSAllowsLocalNetworking NSLocalNetworkUsageDescription LSEnvironment:MallocLargeCache; do
  valor=$(/usr/libexec/PlistBuddy -c "Print :$clave" "$PLIST" 2>/dev/null || echo "<FALTA>")
  printf '%s = %s\n' "$clave" "$valor"
done
if [[ ! -f "$APP/Contents/Resources/es.lproj/InfoPlist.strings" ]]; then
  echo "estreno.sh: falta Contents/Resources/es.lproj/InfoPlist.strings" >&2
  exit 1
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/undaload-estreno.XXXXXX")"
PID=""
limpiar() {
  if [[ -n "$PID" ]] && kill -0 "$PID" 2>/dev/null; then
    kill -TERM "$PID" 2>/dev/null || true
    for _ in 1 2 3 4 5; do
      kill -0 "$PID" 2>/dev/null || break
      sleep 0.5
    done
    kill -KILL "$PID" 2>/dev/null || true
    wait "$PID" 2>/dev/null || true
  fi
  for punto in "$TMP/home/Library/Application Support/Undaload/amule"/montaje-*; do
    if [[ -d "$punto" ]]; then
      /usr/bin/hdiutil detach -force -quiet "$punto" 2>/dev/null || true
    fi
  done
  rm -rf "$TMP"
}
trap limpiar EXIT

mkdir -p "$TMP/home" "$TMP/tmp"
echo ""
echo "=== Arranque en entorno de estreno (${segundos}s, sin foco) ==="
env -i \
  HOME="$TMP/home" \
  USER=estreno \
  LOGNAME=estreno \
  TMPDIR="$TMP/tmp" \
  PATH=/usr/bin:/bin \
  LANG=es_ES.UTF-8 \
  UNDALOAD_SOLO_LOCAL=1 \
  RUNE_OPEN_INACTIVE=1 \
  "$BIN" >"$TMP/stdout.log" 2>"$TMP/stderr.log" &
PID=$!

sleep "$segundos"
if ! kill -0 "$PID" 2>/dev/null; then
  echo "estreno.sh: la app se cerró antes de ${segundos}s" >&2
  cat "$TMP/stdout.log" >&2 || true
  cat "$TMP/stderr.log" >&2 || true
  exit 1
fi
ps -o pid,%cpu,rss,vsz,stat -p "$PID"
kill -TERM "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
PID=""

echo ""
echo "=== Salida de la app ==="
if [[ -s "$TMP/stdout.log" ]]; then cat "$TMP/stdout.log"; else echo "(stdout vacío)"; fi
if [[ -s "$TMP/stderr.log" ]]; then cat "$TMP/stderr.log"; else echo "(stderr vacío)"; fi

echo ""
echo "=== Archivos creados en HOME temporal ==="
find "$TMP/home" -maxdepth 5 -ls
