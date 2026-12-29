#!/usr/bin/env bash
# Firma un Undaload.app.
#
#   scripts/firmar.sh APP            # para este Mac, con la cuenta de Apple de su dueño
#   scripts/firmar.sh APP --publica  # para publicarla, con el certificado «Undaload»
#   scripts/firmar.sh APP --suelta   # sin certificado, para probarla en este Mac
#
# macOS recuerda lo que se le permite a la app (cortafuegos, Accesibilidad, Llavero, carpetas) por el
# «requisito» de su firma. Sin certificado cambia en cada compilación y se pierde todo; con uno, se
# conserva mientras no cambie. La pública no puede ir con una cuenta de Apple: su certificado lleva el
# nombre, el correo y el identificador de la persona. La de este Mac admite además el certificado
# público, para que lo concedido aquí siga valiendo cuando se ponga al día con una publicada.
#
# Cada pieza de dentro se firma por su cuenta y antes que la app, con su propio identificador: con uno para
# todas macOS no las distingue. Las extensiones llevan además los permisos de su caja de arena
# (`macos/permisos.plist`), y sin ellos macOS no las carga. Ninguno pide un perfil de Apple.
#
# La app y los programas que van con ella llevan el modo reforzado de macOS: sin él, cualquier otro programa del Mac puede
# meter una biblioteca suya al abrirlos (`DYLD_INSERT_LIBRARIES`) y hacerse pasar por ellos. Lo que ese modo quita y la app
# necesita está en `macos/app.plist`, con su porqué. Cargar bibliotecas de fuera no está ahí: eso solo lo puede el que
# reproduce los vídeos (`undaload-reproductor`), con su identificador y `macos/reproductor.plist`.
set -euo pipefail
app="${1:?falta la app}"
firma="${FIRMA_PUBLICA:-$(cd "$(dirname "$0")" && pwd)/firma-publica.txt}"
llavero=(${LLAVERO_FIRMA:+--keychain "$LLAVERO_FIRMA"})
no() { printf 'firmar.sh: %s\n' "$*" >&2; exit 1; }

nombre=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist")
huellas=()
if [[ -f "$firma" ]]; then
  while read -r huella; do
    [[ "$huella" =~ ^[0-9A-F]{40}$ ]] || no "no se entiende $firma"
    huellas+=("$huella")
  done < <(grep -v '^#' "$firma")
fi
vale=""
for huella in ${huellas[@]+"${huellas[@]}"}; do
  vale+="${vale:+ or }certificate leaf = H\"$huella\""
done

if [[ "${2:-}" == --publica ]]; then
  # Con el certificado de verdad es para darla: sin las claves dentro no se pondría al día nunca.
  if [[ -z "${FIRMA_PUBLICA:-}" ]]; then
    claves="$(dirname "$firma")/../crates/undaload-actualizar/src/claves.txt"
    cuantas=$(grep -E '^[0-9a-fA-F]{64}$' "$claves" | sort -u | wc -l || true)
    [[ "$cuantas" -ge 2 ]] || no "faltan claves en claves.txt: scripts/publicar.sh --crear-clave, y la de reserva"
  fi
  [[ -n "$vale" ]] || no "falta el certificado: scripts/crear-firma.sh"
  identidad=""
  for huella in "${huellas[@]}"; do
    # Sin -v: nadie ha dicho que se fíe de él, ni hace falta.
    if grep -q "$huella" <<< "$(security find-identity -p codesigning ${LLAVERO_FIRMA:+"$LLAVERO_FIRMA"})"; then
      identidad="$huella"
      break
    fi
  done
  [[ -n "$identidad" ]] || no "el certificado no está en el Llavero: recupéralo de su copia"
elif [[ "${2:-}" == --suelta ]]; then
  llavero=() identidad=- vale=""
else
  llavero=()
  identidad=$(security find-identity -v -p codesigning | awk '/Apple Development|Developer ID/ {print $2; exit}')
  [[ -n "$identidad" ]] || no "no hay una cuenta de Apple con la que firmar"
  equipo=$(security find-certificate -a -Z -p | awk -v h="$identidad" '/^SHA-1/ {si = ($3 == h)} si && !/^SHA/' |
    /usr/bin/openssl x509 -noout -subject | sed -nE 's/.*OU ?= ?([A-Z0-9]{10}).*/\1/p')
  [[ -n "$equipo" ]] || no "el certificado no dice de qué equipo es"
  vale+="${vale:+ or }(anchor apple generic and certificate leaf[subject.OU] = \"$equipo\")"
fi

# firmar RUTA IDENTIFICADOR [MÁS…]
firmar() {
  local que="$1" id="$2" requisito=()
  shift 2
  [[ -z "$vale" ]] || requisito=(-r="designated => identifier \"$id\" and ($vale)")
  # Si la nueva ocupa menos, detrás quedaría un trozo de la de antes, con el nombre y el correo de su dueño.
  codesign --remove-signature "$que"
  codesign --force --timestamp=none ${llavero[@]+"${llavero[@]}"} --sign "$identidad" --identifier "$id" \
    ${requisito[@]+"${requisito[@]}"} "$@" "$que"
}

permisos="$(cd "$(dirname "$0")/.." && pwd)/macos/permisos.plist"
de_la_app="$(dirname "$permisos")/app.plist"
del_reproductor="$(dirname "$permisos")/reproductor.plist"
shopt -s nullglob
for pieza in "$app"/Contents/Frameworks/*.dylib; do firmar "$pieza" "$nombre.$(basename "$pieza" .dylib)"; done
principal=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$app/Contents/Info.plist")
for pieza in "$app"/Contents/MacOS/*; do
  suya=$(basename "$pieza") mas=(--options runtime)
  [[ "$suya" != "$principal" ]] || continue
  # Los demás no necesitan nada de lo que ese modo quita.
  [[ "$suya" != "$principal-reproductor" ]] || mas+=(--entitlements "$del_reproductor")
  firmar "$pieza" "$nombre.${suya#"$principal-"}" "${mas[@]}"
  dice=$(codesign -dv "$pieza" 2>&1)
  [[ "$dice" == *runtime\)* ]] || no "$suya no ha quedado con el modo reforzado"
done
for pieza in "$app"/Contents/{Extensions,PlugIns}/*.appex; do
  firmar "$pieza" "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$pieza/Contents/Info.plist")" --entitlements "$permisos"
  # `Extensions` no cuenta como código anidado: al comprobar la app entera, su firma no se mira.
  codesign --verify --strict "$pieza"
done
firmar "$app" "$nombre" --options runtime --entitlements "$de_la_app"
codesign --verify --deep --strict "$app"
# Con cualquiera de estos, otro programa podría meter una biblioteca suya y usar los permisos de la app.
tiene=$(codesign -d --entitlements - --xml "$app" 2>/dev/null)
case "$tiene" in
  *disable-library-validation* | *allow-dyld-environment-variables*) no "la app admitiría bibliotecas de fuera: mira macos/app.plist" ;;
  *allow-unsigned-executable-memory*) ;;
  *) no "no se leen los permisos con los que ha quedado firmada" ;;
esac
