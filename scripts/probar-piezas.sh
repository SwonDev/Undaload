#!/usr/bin/env bash
# ¿Llegan a la app las piezas de fuera, con su firma y dentro de su caja de arena? ¿Y se queda fuera quien no lo es?
#
#   scripts/probar-piezas.sh            # con la cuenta de Apple de este Mac
#   scripts/probar-piezas.sh --propia   # con un certificado de usar y tirar, como el de la versión pública
#
# No instala nada ni abre ventanas: monta un paquete en una carpeta temporal, pone en el sitio de cada extensión un
# programa que usa su mismo canal con sus mismos permisos, y los ejecuta a mano. Que macOS cargue las de verdad se
# mira con la app instalada (`scripts/comprobar-macos.sh`).
set -euo pipefail
cd "$(dirname "$0")/.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}" UNDALOAD_SOLO_LOCAL=1
compilado="${CARGO_TARGET_DIR:-target}"
obra=$(mktemp -d /private/tmp/undaload-piezas.XXXXXX)
# Lo que deja ver la caja de arena se escribe entero en sus permisos: aquí, una carpeta de la prueba.
datos="Library/Caches/undaload-piezas-$$"
# macOS guarda una caja por identificador, y la app solo contesta a los de verdad: con las extensiones instaladas
# serían las mismas, y no se tocan.
cajas=("$HOME/Library/Containers/es.undaload.app."{atajos,panel,safari})
for caja in "${cajas[@]}"; do
  [[ ! -e "$caja" ]] || { printf 'probar-piezas.sh: ya están instaladas (%s). Pruébalo en otra cuenta del Mac.\n' "$caja" >&2; exit 1; }
done
limpiar() {
  [[ -z "${app_en_marcha:-}" ]] || kill "$app_en_marcha" 2>/dev/null || true
  rm -rf "$obra" "${HOME:?}/$datos" "${cajas[@]}" 2>/dev/null || true
}
trap limpiar EXIT
mal=0
mira() { if grep -qE -- "$2" <<<"$3"; then printf 'bien  %s\n' "$1"; else printf 'MAL   %s: %s\n' "$1" "$3"; mal=1; fi; }

cargo build -q -p undaload-ui --example canal_de_prueba
cargo build -q -p undaload-navegador
cargo build -q -p undaload --bin undaload-reproductor
app="$obra/Undaload.app"
mkdir -p "$app/Contents/MacOS" "$HOME/$datos"
cp "$compilado/debug/examples/canal_de_prueba" "$app/Contents/MacOS/undaload"
cp "$compilado/debug/undaload-navegador" "$app/Contents/MacOS/undaload-navegador"
cp "$compilado/debug/undaload-reproductor" "$app/Contents/MacOS/undaload-reproductor"
/usr/libexec/PlistBuddy -c "Add :CFBundleIdentifier string es.undaload.app" -c "Add :CFBundleExecutable string undaload" \
  -c "Add :CFBundlePackageType string APPL" "$app/Contents/Info.plist" >/dev/null

# El mismo canal de las extensiones, en un programa que se puede ejecutar.
sed "s|Library/Application Support/Undaload/fuera|$datos/fuera|" macos/comun/Canal.swift >"$obra/Canal.swift"
grep -q "$datos" "$obra/Canal.swift"
cat >"$obra/main.swift" <<'S'
import Foundation
let hacer = CommandLine.arguments[1]
let enlaces = CommandLine.arguments.count > 2 ? [CommandLine.arguments[2]] : nil
do {
    let r = try await Canal.pedir(Orden(hacer: hacer, enlaces: enlaces), abriendo: false)
    print(r.bien ? "SÍ" : "NO", r.dice)
} catch { print("FALLO", error) }
let ajena = NSString(string: "/Users/\(NSUserName())/Documents").expandingTildeInPath
print("documentos:", (try? FileManager.default.contentsOfDirectory(atPath: ajena)) == nil ? "cerrados" : "ABIERTOS")
S
mkdir -p "$obra/macos" "$obra/scripts"
sed "s|/Library/Application Support/Undaload/fuera/|/$datos/fuera/|" macos/permisos.plist >"$obra/macos/permisos.plist"
cp scripts/firmar.sh "$obra/scripts/"
cp macos/{app,reproductor}.plist "$obra/macos/"
for pieza in Extensions/Atajos PlugIns/Panel PlugIns/Safari; do
  nombre=$(basename "$pieza"); minusculas=$(tr '[:upper:]' '[:lower:]' <<<"$nombre")
  raiz="$app/Contents/$pieza.appex"
  mkdir -p "$raiz/Contents/MacOS"
  /usr/libexec/PlistBuddy -c "Add :CFBundleIdentifier string es.undaload.app.$minusculas" -c "Add :CFBundleExecutable string $nombre" "$raiz/Contents/Info.plist" >/dev/null
  xcrun --sdk macosx swiftc -O -swift-version 6 "$obra/Canal.swift" "$obra/main.swift" -o "$raiz/Contents/MacOS/$nombre" \
    -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist -Xlinker "$raiz/Contents/Info.plist"
done

if [[ "${1:-}" == --propia ]]; then
  export FIRMA_PUBLICA="$obra/firma.txt" LLAVERO_FIRMA="$obra/prueba.keychain-db" CLAVE_COPIA=prueba
  security create-keychain -p prueba "$LLAVERO_FIRMA"
  security unlock-keychain -p prueba "$LLAVERO_FIRMA"
  scripts/crear-firma.sh "$obra/copia" >/dev/null
  security set-key-partition-list -S apple:,codesign: -s -k prueba "$LLAVERO_FIRMA" >/dev/null 2>&1
  "$obra/scripts/firmar.sh" "$app" --publica 2>/dev/null
else
  FIRMA_PUBLICA="$obra/ninguna" "$obra/scripts/firmar.sh" "$app" 2>/dev/null
fi
mira "firma estricta" '^0$' "$(codesign --verify --deep --strict "$app" >/dev/null 2>&1; echo $?)"

# Otro programa del Mac que quiere meterse en la app al abrirla, para usar lo que la persona le ha permitido a ella.
cat >"$obra/entra.c" <<'C'
#include <stdio.h>
#include <stdlib.h>
__attribute__((constructor)) static void entra(void) {
  FILE *f = fopen(getenv("MARCA"), "w");
  if (f) fclose(f);
}
C
xcrun clang -dynamiclib -o "$obra/entra.dylib" "$obra/entra.c"
cp "$app/Contents/MacOS/undaload" "$obra/sin-reforzar"
codesign --force --sign - "$obra/sin-reforzar" 2>/dev/null
entra() { rm -f "$obra/marca"; MARCA="$obra/marca" DYLD_INSERT_LIBRARIES="$obra/entra.dylib" "$1" "$obra/nada" 0 >/dev/null 2>&1 || true; [[ -e "$obra/marca" ]] && echo entra || echo fuera; }
mira "sin el modo reforzado se entra" '^entra$' "$(entra "$obra/sin-reforzar")"
mira "en la app firmada, no" '^fuera$' "$(entra "$app/Contents/MacOS/undaload")"
mira "en el que reproduce, tampoco" '^fuera$' "$(entra "$app/Contents/MacOS/undaload-reproductor")"
rm -f "$obra/marca"
MARCA="$obra/marca" "$app/Contents/MacOS/undaload-reproductor" --reproductor-aislado "$obra/entra.dylib" >/dev/null 2>&1 || true
mira "el que reproduce solo atiende a la app" '^fuera$' "$([[ -e "$obra/marca" ]] && echo entra || echo fuera)"
mira "y no es la app para macOS" '^Identifier=es\.undaload\.app\.reproductor$' "$(codesign -dv "$app/Contents/MacOS/undaload-reproductor" 2>&1 | grep '^Identifier=')"

"$app/Contents/MacOS/undaload" "$HOME/$datos" 45 >"$obra/app.log" 2>&1 &
app_en_marcha=$!
for _ in {1..100}; do [[ -e "$HOME/$datos/fuera/canal.json" ]] && break; sleep 0.1; done

con() { "$app/Contents/$1" "${@:2}" 2>&1; }
atajos=$(con Extensions/Atajos.appex/Contents/MacOS/Atajos que_se_baja)
mira "Atajos pregunta y se le contesta" 'SÍ No se está descargando nada' "$atajos"
mira "la caja de arena está puesta" 'documentos: cerrados' "$atajos"
mira "el widget puede pausar" 'SÍ No se estaba descargando nada' "$(con PlugIns/Panel.appex/Contents/MacOS/Panel pausar)"
mira "el widget no puede buscar" 'NO Undaload no entiende' "$(con PlugIns/Panel.appex/Contents/MacOS/Panel que_se_baja)"
mira "Safari propone" 'SÍ Te espera en Undaload' "$(con PlugIns/Safari.appex/Contents/MacOS/Safari proponer 'magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Safari')"
mira "y la app lo enseña" 'PROPUESTO magnet.*dn=Safari' "$(cat "$obra/app.log")"

# El recadero, como lo lanza un navegador: cuatro bytes con lo que mide y un JSON.
casa="$obra/casa/Library/Application Support/Undaload"
mkdir -p "$casa"
ln -s "$HOME/$datos/fuera" "$casa/fuera"
recado() { # ORIGEN ENLACE
  python3 -c 'import json,struct,sys; m=json.dumps({"enlaces":[sys.argv[1]]}).encode(); sys.stdout.buffer.write(struct.pack("=I",len(m))+m)' "$2" |
    HOME="$obra/casa" "$app/Contents/MacOS/undaload-navegador" "$1" | tail -c +5
}
nuestra=$(sed -n 's/^const CHROMIUM: &str = "\(.*\)";/\1/p' crates/undaload-navegador/src/main.rs)
mira "un navegador propone" '"bien":true' "$(recado "$nuestra" 'magnet:?xt=urn:btih:1123456789abcdef0123456789abcdef01234567&dn=Navegador')"
mira "y sin contraseñas" 'usuario y una contrase' "$(recado "$nuestra" 'https://yo:clave@a.example/x.torrent')"
mira "otra extensión no puede" '^$' "$(recado chrome-extension://otra/ 'https://a.example/x.torrent' || true)"

# El mismo programa, con la clave en la mano, pero fuera del paquete o firmado por otro.
cp "$app/Contents/PlugIns/Panel.appex/Contents/MacOS/Panel" "$obra/ajeno"
codesign --force --sign - "$obra/ajeno" 2>/dev/null
mira "quien no está en el paquete se queda fuera" 'FALLO noContesta' "$("$obra/ajeno" pausar 2>&1)"
codesign --force --sign - --identifier es.undaload.app.panel "$app/Contents/PlugIns/Panel.appex/Contents/MacOS/Panel" 2>/dev/null
mira "y quien está con otra firma, también" 'FALLO noContesta' "$(con PlugIns/Panel.appex/Contents/MacOS/Panel pausar)"
exit $mal
