#!/usr/bin/env bash
# El router de I2P que usa Undaload, compilado desde el código de su autor. El suyo para Mac es solo de Intel y va sin firma.
#
#   scripts/i2pd.sh CARPETA          # baja el código, lo comprueba y deja en CARPETA un paquete por procesador y sus huellas
#   scripts/i2pd.sh --url arm64      # de dónde lo bajará la app, para la lista de piezas
#
# Cualquiera puede repetirlo: con el mismo Xcode salen los mismos paquetes, byte a byte. No publica nada.
#
# Lleva lo justo: el router y su puente SAM. Sin UPnP, que abriría puertos en el router de casa, y sin su cliente de torrents.
set -euo pipefail

# Cómo se llama el paquete: como i2pd. Si solo cambia OpenSSL o Boost, con un número más: 3.0.0.1.1.
VERSION=3.0.0.1
# Versión y huella de cada código.
I2PD=3.0.0.1
I2PD_SHA=e82d4cdcce71180a42f89a753012db9aa303a792afc3e442802761f099ee39e4
OPENSSL=4.1.1
OPENSSL_SHA=cb6a1080edd2f71fd0cf785d57df479fe67998aa166151f407cb50e50db8fc62
BOOST=1.93.0
BOOST_SHA=1baff5ff15cf3a36b09711761b2487bab4ad8a32b752419e60ea0c99ee04320f
# El macOS más antiguo en el que abre Undaload.
MACOS=13.0
# La fecha de lo de dentro es la de la versión, y no la de hoy: si no, cada vez saldría otra huella.
FECHA=1792803654

aqui=$(cd "$(dirname "$0")/.." && pwd)
no() { printf 'i2pd.sh: %s\n' "$*" >&2; exit 1; }
paquete() { printf 'i2pd-%s-macos-%s.tar.gz' "$VERSION" "$1"; }

if [[ "${1:-}" == --url ]]; then
  repositorio=$(sed -n 's/^pub const REPOSITORIO: &str = "\(.*\)";/\1/p' "$aqui/crates/undaload-actualizar/src/origen.rs")
  printf 'https://github.com/%s/releases/download/i2pd-%s/%s\n' "$repositorio" "$VERSION" "$(paquete "${2:?falta el procesador}")"
  exit
fi

destino="${1:?falta la carpeta donde dejarlo}"
mkdir -p "$destino"; destino=$(cd "$destino" && pwd)
obra=$(mktemp -d "${TMPDIR:-/tmp}/undaload-i2pd.XXXXXX"); obra=$(cd "$obra" && pwd -P)
trap 'rm -rf "$obra"' EXIT
export SOURCE_DATE_EPOCH=$FECHA ZERO_AR_DATE=1 MACOSX_DEPLOYMENT_TARGET=$MACOS LC_ALL=C TZ=UTC
# Por el entorno y no como opción: OpenSSL guarda dentro la orden con que se compila, y la carpeta de Xcode cambia de un Mac a otro.
SDKROOT=$(xcrun --sdk macosx --show-sdk-path); export SDKROOT
a_la_vez=${I2PD_A_LA_VEZ:-$(sysctl -n hw.ncpu)}

# traer NOMBRE DIRECCIÓN HUELLA: a I2PD_FUENTES si se da, para no bajarlo cada vez.
fuentes=${I2PD_FUENTES:-$obra/fuentes}; mkdir -p "$fuentes"
traer() {
  [[ -f "$fuentes/$1" ]] || curl -fsSL --proto '=https' --retry 3 -o "$fuentes/$1" "$2"
  [[ "$(shasum -a 256 "$fuentes/$1" | cut -d' ' -f1)" == "$3" ]] || { rm -f "$fuentes/$1"; no "$1 no es el que tiene que ser"; }
}
traer "i2pd-$I2PD.tar.gz" "https://github.com/PurpleI2P/i2pd/archive/refs/tags/$I2PD.tar.gz" "$I2PD_SHA"
traer "openssl-$OPENSSL.tar.gz" "https://github.com/openssl/openssl/releases/download/openssl-$OPENSSL/openssl-$OPENSSL.tar.gz" "$OPENSSL_SHA"
traer "boost-$BOOST-b2-nodocs.tar.xz" "https://github.com/boostorg/boost/releases/download/boost-$BOOST/boost-$BOOST-b2-nodocs.tar.xz" "$BOOST_SHA"
mkdir -p "$obra"/{i2pd,boost}
tar -xf "$fuentes/i2pd-$I2PD.tar.gz" -C "$obra/i2pd" --strip-components 1
# De Boost, solo sus cabeceras y esa biblioteca: entero son cien mil archivos.
tar -xf "$fuentes/boost-$BOOST-b2-nodocs.tar.xz" -C "$obra/boost" --strip-components 1 \
  "boost-$BOOST/boost" "boost-$BOOST/libs/program_options/src" "boost-$BOOST/LICENSE_1_0.txt"

# Lo que entra en el programa: de Boost, solo la biblioteca que lee las opciones.
{
  (cd "$obra/i2pd" && ls libi2pd/*.cpp libi2pd_client/*.cpp i18n/*.cpp daemon/*.cpp | sed 's|^|i2pd/|')
  (cd "$obra/boost" && find libs/program_options/src -name '*.cpp' | sort | sed 's|^|boost/|')
} >"$obra/lista"

for procesador in arm64 x86_64; do
  suya="$obra/$procesador"; mkdir -p "$suya"/{openssl,obj}
  comunes=(-arch "$procesador" "-mmacosx-version-min=$MACOS" -fstack-protector-strong)

  tar -xf "$fuentes/openssl-$OPENSSL.tar.gz" -C "$suya/openssl" --strip-components 1
  (cd "$suya/openssl" && CC="clang ${comunes[*]}" ./Configure "darwin64-$procesador-cc" --prefix=/i2pd --openssldir=/i2pd/ssl \
    no-shared no-module no-apps no-tests no-docs no-legacy no-engine no-comp no-ui-console &&
    make -j"$a_la_vez" build_generated && make -j"$a_la_vez" libcrypto.a libssl.a) >"$suya/openssl.log" 2>&1 ||
    { tail -30 "$suya/openssl.log" >&2; no "OpenSSL no compila para $procesador"; }

  UNO="$(printf '%q ' clang++ "${comunes[@]}" "-ffile-prefix-map=$obra=/i2pd" -std=c++20 -Os -w -D_FORTIFY_SOURCE=2 -DNDEBUG -DMAC_OSX -DNO_TORRENTS \
    -I"$suya/openssl/include" -I"$obra/boost" \
    -I"$obra/i2pd/libi2pd" -I"$obra/i2pd/libi2pd_client" -I"$obra/i2pd/i18n" -I"$obra/i2pd/daemon")"
  export UNO OBRA=$obra SUYA=$suya
  # shellcheck disable=SC2016
  xargs -P "$a_la_vez" -I{} bash -c 'o="$SUYA/obj/$(tr / _ <<<"{}").o"; eval "$UNO -c $OBRA/{} -o $o"' <"$obra/lista" 2>"$suya/i2pd.log" ||
    { head -30 "$suya/i2pd.log" >&2; no "i2pd no compila para $procesador"; }

  dentro="$suya/i2pd-$VERSION"; mkdir -p "$dentro/certificados/reseed" "$dentro/licencias"
  # En un orden fijo: con otro, saldría otro programa.
  find "$suya/obj" -name '*.o' | sort | tr '\n' '\0' |
    xargs -0 clang++ "${comunes[@]}" -Wl,-dead_strip -Wl,-reproducible -o "$dentro/i2pd" "$suya/openssl/libssl.a" "$suya/openssl/libcrypto.a" -lz
  strip -x "$dentro/i2pd"
  codesign --force --sign - --identifier es.undaload.i2pd "$dentro/i2pd" 2>/dev/null
  # Nada de fuera de macOS: si no, no abriría en otro Mac.
  ! otool -L "$dentro/i2pd" | tail -n +2 | grep -vE '^\s+/(usr/lib|System/Library)/' || no "lleva algo de fuera"
  ! LC_ALL=C grep -aqE "$obra|/Users/" "$dentro/i2pd" || no "lleva dentro el nombre de una carpeta de este Mac"

  cp "$obra"/i2pd/contrib/certificates/reseed/*.crt "$dentro/certificados/reseed/"
  cp "$obra/i2pd/LICENSE" "$dentro/licencias/i2pd.txt"
  cp "$suya/openssl/LICENSE.txt" "$dentro/licencias/openssl.txt"
  cp "$obra/boost/LICENSE_1_0.txt" "$dentro/licencias/boost.txt"
  cat >"$dentro/LEEME.txt" <<T
i2pd $VERSION para macOS $MACOS o posterior ($procesador), compilado por Undaload con scripts/i2pd.sh.
No es un programa oficial de sus autores: https://github.com/PurpleI2P/i2pd

i2pd $I2PD       $I2PD_SHA
OpenSSL $OPENSSL   $OPENSSL_SHA
Boost $BOOST     $BOOST_SHA
T
  chmod -R u=rwX,go=rX "$dentro"
  find "$dentro" -exec touch -h -t "$(date -u -r "$FECHA" +%Y%m%d%H%M.%S)" {} +
  (cd "$suya" && find "i2pd-$VERSION" -type f | sort |
    tar -cf - --format ustar --uid 0 --gid 0 --uname '' --gname '' --no-mac-metadata --no-xattrs -T - | gzip -9n) >"$destino/$(paquete "$procesador")"
done
(cd "$destino" && shasum -a 256 "$(paquete arm64)" "$(paquete x86_64)" | tee "i2pd-$VERSION.sha256")
