#!/usr/bin/env bash
# Deja lista una versión de Undaload, sin subir nada: compila, firma, hace el paquete, el manifiesto
# firmado y las notas, y comprueba que la app de quien ya la tiene la aceptaría.
#
#   scripts/publicar.sh                       # la versión de Cargo.toml, en publicado/VERSION/
#   scripts/publicar.sh --ensayo              # sin clave ni certificado de verdad, en target/ensayo/
#   scripts/crear-firma.sh CARPETA            # una vez: el certificado «Undaload», con su copia
#   scripts/publicar.sh --crear-clave         # una vez: la clave, en el Llavero de este Mac
#   scripts/publicar.sh --crear-clave reserva # en otro Mac: la que valdrá si se pierde la primera
#
# Sin las dos claves no sigue: con una sola, si se pierde, nadie volvería a ponerse al día.
#
# Para subirla, `scripts/subir.sh VERSION`, que pide confirmación.
set -euo pipefail
cd "$(dirname "$0")/.."
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}" CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
base="${CARGO_TARGET_DIR:-$PWD/target}"
claves=crates/undaload-actualizar/src/claves.txt

no() { printf 'publicar.sh: %s\n' "$*" >&2; exit 1; }

cargo build -q --release -p undaload-publicar
publicar="$base/release/undaload-publicar"

ensayo=0
case "${1:-}" in
  --crear-clave) exec "$(scripts/herramienta.sh "$publicar")" crear-clave "${2:-principal}" "$claves" ;;
  --ensayo) ensayo=1 ;;
  '') ;;
  *) no "argumento desconocido: $1" ;;
esac
# El mismo día de salir, con los avisos de ese día.
scripts/avisos.sh

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
salida="publicado/$version"
if [[ $ensayo -eq 1 ]]; then
  salida="$base/ensayo"
  rm -rf "$salida"
fi
[[ ! -e "$salida" ]] || no "$salida ya existe: sube la versión en Cargo.toml o bórrala"
# Un número se usa una vez, aunque se retirara: quien ya vio aquella no aceptaría otra con el mismo.
if [[ $ensayo -eq 0 ]] && grep -qxF "$version" scripts/publicadas.txt; then
  no "la $version ya se publicó: sube la versión en Cargo.toml"
fi
if [[ $ensayo -eq 0 ]]; then
  publicar=$(scripts/herramienta.sh "$publicar")
  "$publicar" comprobar
fi
notas=$("$publicar" notas "$version")
# Lo que baja y ocupa al estrenarla lo mide la app: donde se cuente, tiene que decir lo mismo.
cifras=$("$publicar" cuanto-baja)
while IFS= read -r linea; do
  llano=$(tr '.' ',' <<<"$linea")
  [[ "$llano" == *"${cifras%|*}"* && "$llano" == *"${cifras#*|}"* ]] ||
    no "la app dice que baja ${cifras%|*} y ocupa ${cifras#*|}, y un documento dice otra cosa: ${linea:0:160}"
done < <(grep -hE '[0-9]+([.,][0-9]+)? [MG]B' docs/instalar.md docs/instalar.en.md "docs/novedades/$version.md" 2>/dev/null | grep -iE 'programas|programs')
[[ "$(grep -cF "${cifras%|*}" docs/instalar.md)" -ge 1 ]] || no "docs/instalar.md ya no cuenta lo que baja la primera vez"

# Ni la carpeta de quien compila, ni la de lo compilado, ni la suya de Rust pueden acabar dentro del programa.
export CARGO_TARGET_DIR="$base/publicar"
# Gana la última que coincide: de la más ancha a la más estrecha.
export RUSTFLAGS="--remap-path-prefix=$HOME=/casa --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$PWD=/undaload --remap-path-prefix=$base=/compila"
export CFLAGS="-ffile-prefix-map=$HOME=/casa -ffile-prefix-map=$PWD=/undaload -ffile-prefix-map=$base=/compila" CXXFLAGS="-ffile-prefix-map=$HOME=/casa -ffile-prefix-map=$PWD=/undaload -ffile-prefix-map=$base=/compila"
rm -rf target/bundle
scripts/bundle.sh
app=target/bundle/Undaload.app

mkdir -p "$salida"
prueba=$(mktemp -d)
trap 'rm -rf "$prueba"' EXIT
if [[ $ensayo -eq 1 ]]; then
  export FIRMA_PUBLICA="$prueba/firma.txt" LLAVERO_FIRMA="$prueba/ensayo.keychain-db" CLAVE_COPIA=ensayo
  security create-keychain -p ensayo "$LLAVERO_FIRMA"
  security unlock-keychain -p ensayo "$LLAVERO_FIRMA"
  scripts/crear-firma.sh "$prueba/copia" >/dev/null
  security set-key-partition-list -S apple:,codesign: -s -k ensayo "$LLAVERO_FIRMA" >/dev/null 2>&1
fi
scripts/firmar.sh "$app" --publica

# Con la firma puesta: nada de la persona puede ir dentro, tampoco lo de su cuenta de Apple.
quien=("$HOME" "$PWD" "/$(basename "$(dirname "$PWD")")/" "$(id -un)" "$(id -F)" "$(hostname -s)" "Apple Development")
correo=$(git config user.email 2>/dev/null || true)
[[ -z "$correo" ]] || quien+=("$correo")
# Un ensayo no le pregunta nada al Llavero.
while read -r suyo; do [[ -z "$suyo" ]] || quien+=("$suyo"); done < <(
  [[ -z "${UNDALOAD_SIN_LLAVERO:-}" ]] || exit 0
  security find-identity -v -p codesigning | sed -nE 's/.*"[^:]*: ([^"(]*[^ "(]) *\(([A-Z0-9]+)\)".*/\1\n\2/p'
  security find-certificate -c 'Apple Development' -p 2>/dev/null | /usr/bin/openssl x509 -noout -subject 2>/dev/null |
    sed -nE 's/.*OU ?= ?([A-Z0-9]{10}).*/\1/p'
)
encontrado=$(printf '%s\0' "${quien[@]}" | python3 -c '
import os, sys
datos = [d for d in sys.stdin.buffer.read().split(b"\0") if len(d.decode()) >= 4]
assert datos
for raiz, _, nombres in os.walk(sys.argv[1]):
    for n in nombres:
        ruta = os.path.join(raiz, n)
        dentro = (os.readlink(ruta).encode() if os.path.islink(ruta) else open(ruta, "rb").read()).lower()
        for d in datos:
            if d.lower() in dentro:
                sys.exit(print(f"{ruta}, que empieza por «{d.decode()[:3]}»"))
print("nada")' "$app")
[[ "$encontrado" == nada ]] || no "dentro de la app hay un dato personal: $encontrado"

# Que arranque y que pueda con unos datos, sin abrir ventana.
mkdir -p "$prueba/datos"
ditto "$app" "$prueba/Undaload.app"
(cd "$prueba" && HOME="$prueba" Undaload.app/Contents/MacOS/undaload --ensayar-1 "$prueba/datos") || no "la app no pasa el ensayo"
rm -rf "$prueba/Undaload.app"

mkdir -p "$prueba/paquete"
ditto "$app" "$prueba/paquete/Undaload.app"
arquitectura=$(lipo -archs "$app/Contents/MacOS/undaload")
case "$arquitectura" in
  arm64) plataforma=darwin-aarch64 ;;
  x86_64) plataforma=darwin-x86_64 ;;
  *) no "no sé publicar para $arquitectura" ;;
esac
paquete="$salida/Undaload-$version-$plataforma.tar.zst"
"$publicar" empaquetar "$prueba/paquete" "$paquete"
# Para quien la descarga por primera vez.
scripts/disco.sh "$salida/Undaload.dmg"
scripts/avisos.py >"$salida/LICENCIAS-DE-TERCEROS.txt"
if [[ -f "docs/novedades/$version.md" ]]; then cp "docs/novedades/$version.md" "$salida/notas.md"; else printf '%s\n' "$notas" >"$salida/notas.md"; fi
(cd "$salida" && shasum -a 256 -- *.dmg *.tar.zst LICENCIAS-DE-TERCEROS.txt >SHA256SUMS)
if [[ $ensayo -eq 1 ]]; then
  printf '\nEnsayo hecho, sin manifiesto: %s\n' "$salida"
  exit
fi
"$publicar" firmar "$version" "$plataforma" "$paquete" "$salida"

printf '\nLista en %s:\n' "$salida"
ls -lh "$salida" | awk 'NR > 1 {print "  " $5 "  " $NF}'
printf 'Aún no se ha subido nada. Para hacerlo: scripts/subir.sh %s\n' "$version"
