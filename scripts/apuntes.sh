#!/usr/bin/env bash
# Deja en DESTINO el programa con el que Undine guarda lo que sabe de la persona (Engram, MIT), para meterlo en la app. Es el que publican
# sus autores, tal cual: se comprueba con la suma que está escrita en `componentes/apuntes.rs`, y no se mete ningún otro.
#
#   scripts/apuntes.sh arm64|x86_64 DESTINO
set -euo pipefail
cd "$(dirname "$0")/.."
procesador="${1:?arm64 o x86_64}"
destino="${2:?dónde se deja}"
fuente=crates/undaload-engines/src/componentes/apuntes.rs
version=$(sed -nE 's/.*VERSION: &str = "([^"]+)".*/\1/p' "$fuente")
# El suyo de Intel se llama de otra manera.
suyo=arm64
[[ "$procesador" == arm64 ]] || suyo=amd64
suma=$(grep -A2 "\"$suyo\"," "$fuente" | grep -oE '[0-9a-f]{64}' | head -1 || true)
[[ -n "$version" && -n "$suma" ]] || { printf 'apuntes.sh: no se sabe cuál es el de %s\n' "$procesador" >&2; exit 1; }

guardado="${CARGO_TARGET_DIR:-target}/de-fuera/$suma.tar.gz"
if [[ "$(shasum -a 256 "$guardado" 2>/dev/null | cut -d' ' -f1)" != "$suma" ]]; then
  mkdir -p "$(dirname "$guardado")"
  curl -fsSL --proto '=https' --retry 3 -o "$guardado.parte" \
    "https://github.com/Gentleman-Programming/engram/releases/download/v$version/engram_${version}_darwin_$suyo.tar.gz"
  mv "$guardado.parte" "$guardado"
fi
if [[ "$(shasum -a 256 "$guardado" | cut -d' ' -f1)" != "$suma" ]]; then
  rm -f "$guardado"
  printf 'apuntes.sh: lo descargado no es lo que tenía que ser\n' >&2
  exit 1
fi
aparte=$(mktemp -d)
trap 'rm -rf "$aparte"' EXIT
tar -xzf "$guardado" -C "$aparte" engram
[[ "$(lipo -archs "$aparte/engram")" == "$procesador" ]] || { printf 'apuntes.sh: es de otro procesador\n' >&2; exit 1; }
mkdir -p "$(dirname "$destino")"
install -m 755 "$aparte/engram" "$destino"
