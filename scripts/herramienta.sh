#!/usr/bin/env bash
# Firma la herramienta que usa las claves del Llavero con la cuenta de Apple de este Mac, y dice dónde queda.
#
# macOS recuerda qué programa guardó cada clave. Sin firma, uno recién compilado es otro programa y pide la contraseña del
# Mac cada vez; con ella lo reconoce. Esta herramienta no se reparte: que lleve el nombre de su dueño no sale de aquí.
#
#   scripts/herramienta.sh PROGRAMA
set -euo pipefail
programa="${1:?falta el programa}"
identidad=$(security find-identity -v -p codesigning | awk '/Apple Development|Developer ID/ {print $2; exit}')
if [[ -z "$identidad" ]]; then
  printf '%s\n' "$programa"
  exit
fi
firmado="$programa-firmado"
cp -f "$programa" "$firmado"
codesign --force --timestamp=none --sign "$identidad" --identifier es.undaload.publicar "$firmado" 2>/dev/null
printf '%s\n' "$firmado"
