#!/usr/bin/env bash
# Crea, una sola vez, los certificados con los que se firma la versión pública: «Undaload», y nada más.
#
#   scripts/crear-firma.sh CARPETA_DE_LA_COPIA
#
# El principal queda en el Llavero de quien publica y en la copia; el de reserva, solo en la copia. Las
# dos copias van cifradas con la contraseña que se escriba. Guarda la carpeta fuera de este Mac.
#
# Si se pierde este Mac: abre la copia con doble clic en otro. Si se pierde el principal, se firma con el
# de reserva y nadie nota nada, porque la app ya admite los dos. Si se pierden AMBOS, ninguna Undaload ya
# instalada se vuelve a poner al día: solo pone versiones firmadas con uno de los dos, además de con la
# clave del manifiesto. Cada persona tendría que descargarla otra vez a mano, y macOS le volvería a
# preguntar por los permisos y por lo que guarda el Llavero. Guarda esta copia, y sobre todo la del de
# reserva, con el mismo cuidado que las claves de publicar y en un sitio distinto de este Mac. Que
# caduquen no estorba: lo que se firmó antes sigue valiendo.
set -euo pipefail
copia="${1:?falta la carpeta donde guardar la copia}"
firma="${FIRMA_PUBLICA:-$(cd "$(dirname "$0")" && pwd)/firma-publica.txt}"
no() { printf 'crear-firma.sh: %s\n' "$*" >&2; exit 1; }
[[ ! -e "$firma" ]] || no "ya está creada ($firma). Con otra, todos perderían los permisos"
mkdir -p "$copia"
for cual in principal reserva; do
  [[ ! -e "$copia/undaload-$cual.p12" ]] || no "en $copia ya hay una copia"
done
if [[ -n "${CLAVE_COPIA:-}" ]]; then
  clave="$CLAVE_COPIA"
else
  read -rsp 'Contraseña para la copia: ' clave && echo
  read -rsp 'Otra vez: ' otra && echo
  [[ -n "$clave" && "$clave" == "$otra" ]] || no "no coinciden"
fi
[[ "$clave" != *[\"\\]* ]] || no "la contraseña no puede llevar comillas ni barras"

obra=$(mktemp -d)
trap 'rm -rf "$obra"' EXIT
chmod 700 "$obra"
cat >"$obra/que.cnf" <<'CNF'
[req]
distinguished_name = quien
x509_extensions = para
prompt = no
[quien]
CN = Undaload
[para]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CNF
{
  echo '# Certificados con los que se firma la versión pública, por su huella SHA-1: el principal y el de'
  echo '# reserva. Van en el requisito de la firma. Si cambian, todos pierden los permisos concedidos.'
} >"$obra/firma"
for cual in principal reserva; do
  # Veinte años: es el tiempo durante el que vale lo que ya esté instalado.
  /usr/bin/openssl req -x509 -newkey rsa:3072 -nodes -days 7300 -config "$obra/que.cnf" \
    -keyout "$obra/$cual.key" -out "$obra/$cual.pem" 2>/dev/null
  CLAVE="$clave" /usr/bin/openssl pkcs12 -export -name "Undaload" -inkey "$obra/$cual.key" \
    -in "$obra/$cual.pem" -out "$obra/$cual.p12" -passout env:CLAVE
  /usr/bin/openssl x509 -in "$obra/$cual.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g' >>"$obra/firma"
done
# Solo `codesign` puede usarla sin preguntar. La contraseña del Llavero la pide macOS, no este guion.
# Por la entrada: en la línea de órdenes la contraseña la vería cualquier programa.
printf 'import "%s" -P "%s" -T /usr/bin/codesign -k "%s"\n' "$obra/principal.p12" "$clave" \
  "${LLAVERO_FIRMA:-$HOME/Library/Keychains/login.keychain-db}" | security -i >/dev/null
# `security -i` acaba bien aunque la orden falle.
principal=$(grep -v '^#' "$obra/firma" | head -1)
security find-identity -p codesigning "${LLAVERO_FIRMA:-$HOME/Library/Keychains/login.keychain-db}" | grep "$principal" >/dev/null ||
  no "el certificado no ha entrado en el llavero"
for cual in principal reserva; do cp "$obra/$cual.p12" "$copia/undaload-$cual.p12"; done
cp "$obra/firma" "$firma"
printf 'Creada. Copia cifrada en %s: llévala fuera de este Mac.\n' "$copia"
