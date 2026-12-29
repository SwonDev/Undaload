#!/usr/bin/env bash
# Mete target/bundle/Undaload.app en un disco con el acceso a Aplicaciones.
#
#   scripts/disco.sh [DESTINO.dmg]
set -euo pipefail
cd "$(dirname "$0")/.."
app=target/bundle/Undaload.app
disco="${1:-target/bundle/Undaload.dmg}"
[[ -d "$app" ]] || { echo "disco.sh: antes hay que empaquetar con scripts/bundle.sh" >&2; exit 1; }

# Un certificado de Apple lleva dentro el nombre y el identificador de su dueño. El propio, «Undaload», no.
firma=$(codesign -dvv "$app" 2>&1)
ajena=$(sed -n '/^Authority=Undaload$/d; s/^Authority=//p' <<<"$firma")
if [[ -n "$ajena" ]]; then
  echo "disco.sh: la app va firmada con un certificado personal; empaqueta sin --instalar" >&2
  exit 1
fi

carpeta=$(mktemp -d "${TMPDIR:-/tmp}/undaload-disco.XXXXXX")
trap 'rm -rf "$carpeta"' EXIT
ditto --norsrc --noextattr "$app" "$carpeta/Undaload.app"
ln -s /Applications "$carpeta/Aplicaciones"
hdiutil create -quiet -ov -volname Undaload -srcfolder "$carpeta" -fs APFS -format ULFO "$disco"
codesign --verify --deep --strict "$carpeta/Undaload.app"
echo "$disco"
