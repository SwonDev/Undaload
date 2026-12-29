#!/usr/bin/env bash
# Empaqueta Undaload.app con `rune bundle` y, con --instalar, la copia a /Applications.
#
#   scripts/bundle.sh              # bundle release en target/bundle/
#   scripts/bundle.sh --instalar   # además lo copia a /Applications/Undaload.app
#   scripts/bundle.sh --dry-run    # resuelve el plan y emite receipt sin compilar
#
# Va todo junto: la app, el que reproduce los vídeos (`crates/undaload/src/bin/undaload-reproductor.rs`), el recadero de los navegadores (`crates/undaload-navegador`), quien ejecuta las
# extensiones de la persona (`crates/undaload-extension`) y las piezas en Swift
# (`scripts/piezas.sh`: Atajos, widget y control, Safari, el puente con WidgetKit y quien oye y traduce).
#
# El empaquetado (Info.plist, icono, firma) lo resuelve rune desde rune.toml; aquí
# sólo se fija el toolchain y se limita la memoria del enlace con CARGO_BUILD_JOBS.
set -euo pipefail

cd "$(dirname "$0")/.."

export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

instalar=0
dry=0
for arg in "$@"; do
  case "$arg" in
    --instalar) instalar=1 ;;
    --dry-run) dry=1 ;;
    *) printf 'bundle.sh: argumento desconocido: %s\n' "$arg" >&2; exit 2 ;;
  esac
done

args=(--format app --json)
# Apache-2.0 pide que su texto y su atribución acompañen al programa.
for archivo in LICENSE-APACHE NOTICE PROCEDENCIA.md; do
  args+=(--resource "vendor/librqbit/$archivo:licencias/librqbit/$archivo")
done
# La de Undaload.
args+=(--resource "LICENSE:licencias/undaload/LICENSE")
# Y MIT, que su aviso vaya en cada copia.
args+=(--resource "licencias/tern.txt:licencias/tern/LICENSE")
# La voz y los sonidos no van con la MIT: su nota va con ellos.
args+=(--resource "crates/undaload-voz/audios/LICENSE:licencias/voz-y-sonidos/LICENSE")
if [[ "$dry" -eq 1 ]]; then args+=(--dry-run); fi
opciones=()
# `rune bundle` busca el binario en target/ aunque cargo compile en otra carpeta.
# Con --bin-path no compila: se hace antes, para no empaquetar nunca un binario viejo.
compilado="${CARGO_TARGET_DIR:-target}"
if [[ "$dry" -eq 0 ]]; then
  # Lo que solo se escribe en Swift. Primero: el puente con el widget se enlaza dentro de la app.
  scripts/piezas.sh "$compilado/piezas"
  UNDALOAD_PUENTE=$(cat "$compilado/piezas/puente/busca")
  export UNDALOAD_PUENTE
  # De una vez y con lo mismo: por separado se compilaría todo dos veces.
  cargo build --release -p undaload --bin undaload --bin undaload-reproductor ${opciones[@]+"${opciones[@]}"}
fi
if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then args+=(--bin-path "$CARGO_TARGET_DIR/release/undaload"); fi
if [[ "$dry" -eq 0 ]]; then
  # Lo que va dentro además de la app: el recadero de los navegadores y quien ejecuta las extensiones.
  cargo build --release -p undaload-navegador
  # Quien ejecuta las extensiones de la persona: otro programa, con su propio `Cargo.lock`.
  (cd crates/undaload-extension && CARGO_TARGET_DIR="$(cd ../.. && mkdir -p "$compilado" && cd "$compilado" && pwd)/extension" cargo build --release --locked)
fi

rune bundle -p undaload "${args[@]}"

# La app tiene que abrir en cualquier Mac: solo puede depender de lo que trae macOS.
if [[ "$dry" -eq 0 ]]; then
  # Por su nombre: al lado puede quedar una compilada con otro.
  app=target/bundle/Undaload.app
  if [[ ! -d "$app" ]]; then
    printf 'bundle.sh: no se encontró el bundle\n' >&2
    exit 1
  fi
  # Quien carga la libmpv, con su identificador: a la app no se le deja cargar nada de fuera.
  cp "$compilado/release/undaload-reproductor" "$app/Contents/MacOS/undaload-reproductor"
  cp "$compilado/release/undaload-navegador" "$app/Contents/MacOS/undaload-navegador"
  cp "$compilado/piezas/MacOS/undaload-lengua" "$app/Contents/MacOS/undaload-lengua"
  cp "$compilado/extension/release/undaload-extension" "$app/Contents/MacOS/undaload-extension"
  # Donde Undine guarda lo que sabe de la persona: va dentro, para no depender de que se pueda descargar.
  bash scripts/apuntes.sh "$(lipo -archs "$app/Contents/MacOS/undaload")" "$app/Contents/MacOS/undaload-apuntes"
  # Los nombres de las funciones de dentro son la quinta parte del programa y solo sirven para leer un fallo: van en una
  # copia aparte. `atos -o target/bundle/undaload-con-nombres -l CARGA DIRECCIÓN` los pone.
  cp -c "$app/Contents/MacOS/undaload" target/bundle/undaload-con-nombres 2>/dev/null ||
    cp "$app/Contents/MacOS/undaload" target/bundle/undaload-con-nombres
  strip -x "$app"/Contents/MacOS/undaload{,-reproductor,-navegador}
  # Las de antes llevaban aquí una biblioteca.
  rm -rf "$app/Contents/Frameworks"
  for carpeta in Extensions PlugIns; do
    rm -rf "$app/Contents/$carpeta"
    cp -R "$compilado/piezas/$carpeta" "$app/Contents/$carpeta"
  done
  ejecutables=("$app"/Contents/MacOS/undaload{,-reproductor,-navegador,-lengua,-extension,-apuntes} "$app"/Contents/{Extensions,PlugIns}/*.appex/Contents/MacOS/*)
  # La primera línea de cada biblioteca es ella misma.
  ajenas=$(for e in "${ejecutables[@]}"; do otool -L "$e" | tail -n +2 | awk '{print $1}'; done |
    grep -vE '^(/System/|/usr/lib/|@rpath/libswift)' | sort -u || true)
  [[ "$(otool -L "$app/Contents/MacOS/undaload")" == *WidgetKit* ]] ||
    { printf 'bundle.sh: la app no lleva el puente con el widget: no se pondría al día\n' >&2; exit 1; }
  if [[ -n "$ajenas" ]]; then
    printf 'bundle.sh: la app depende de bibliotecas que no trae macOS:\n%s\n' "$ajenas" >&2
    exit 1
  fi
  plist="$app/Contents/Info.plist"
  # Entre dos con la misma versión, cuál es: la ficha del Finder la enseña entre paréntesis.
  if [[ -n "${UNDALOAD_COMPILACION:-}" ]]; then
    /usr/libexec/PlistBuddy -c "Set :CFBundleVersion $UNDALOAD_COMPILACION" "$plist"
  fi
  # De qué copia es: la app la compara con la suya antes de cambiarse por otra.
  /usr/libexec/PlistBuddy -c 'Delete :UndaloadCopia' "$plist" 2>/dev/null || true
  # Lo que macOS añade a los menús sigue el idioma que declara la app.
  /usr/libexec/PlistBuddy -c 'Set :CFBundleDevelopmentRegion es' "$plist"
  /usr/libexec/PlistBuddy -c 'Delete :CFBundleLocalizations' "$plist" 2>/dev/null || true
  /usr/libexec/PlistBuddy -c 'Add :CFBundleLocalizations array' \
    -c 'Add :CFBundleLocalizations:0 string es' -c 'Add :CFBundleLocalizations:1 string en' \
    -c 'Add :CFBundleLocalizations:2 string zh-Hans' "$plist"
  # Lo que se envía a la tele se sirve desde este Mac sin cifrar y por su dirección de casa: sin
  # esto macOS no deja que AVPlayer lo abra. Hacia Internet todo sigue siendo https.
  /usr/libexec/PlistBuddy -c 'Delete :NSAppTransportSecurity' "$plist" 2>/dev/null || true
  /usr/libexec/PlistBuddy -c 'Delete :NSLocalNetworkUsageDescription' "$plist" 2>/dev/null || true
  /usr/libexec/PlistBuddy -c 'Add :NSAppTransportSecurity:NSAllowsLocalNetworking bool true' \
    -c 'Add :NSLocalNetworkUsageDescription string Para encontrar las teles y los altavoces de casa cuando quieras ver algo en ellos y que puedan pedir a este Mac lo que les envías, para mandar y recibir con tus otros aparatos si lo enciendes, y para abrir los puertos en tu router.' "$plist"
  # «Al acabar, apagar el Mac» se lo pide a macOS como lo haría su menú, y macOS pregunta una vez.
  /usr/libexec/PlistBuddy -c 'Delete :NSAppleEventsUsageDescription' "$plist" 2>/dev/null || true
  /usr/libexec/PlistBuddy -c 'Add :NSAppleEventsUsageDescription string Para apagar el Mac cuando acaben las descargas, si se lo pides.' "$plist"
  # Que macOS recoja lo grande en cuanto se suelta (portadas abiertas, catálogos): si no, sigue contando como de la app.
  # Se pone antes de abrirla, y no está documentada; si un día no vale, no pasa nada.
  /usr/libexec/PlistBuddy -c 'Delete :LSEnvironment' "$plist" 2>/dev/null || true
  /usr/libexec/PlistBuddy -c 'Add :LSEnvironment:MallocLargeCache string 0' "$plist"
  # `actool` saca este archivo encogiendo las capas; el nuestro lleva un dibujo por tamaño.
  cp design/icons/OlaDePuntos.icns "$app/Contents/Resources/OlaDePuntos.icns"
  # Servicios del Finder y de la selección de cualquier app.
  /usr/libexec/PlistBuddy -c 'Delete :NSServices' "$plist" 2>/dev/null || true
  /usr/libexec/PlistBuddy -c "Merge scripts/servicios.plist" "$plist"
  # Lo que se abre con doble clic o desde «Abrir con».
  for clave in CFBundleDocumentTypes UTExportedTypeDeclarations UTImportedTypeDeclarations; do
    /usr/libexec/PlistBuddy -c "Delete :$clave" "$plist" 2>/dev/null || true
  done
  /usr/libexec/PlistBuddy -c 'Merge scripts/tipos.plist' "$plist"
  plutil -lint "$plist" >/dev/null
  mkdir -p "$app/Contents/Resources/es.lproj"
  printf 'CFBundleDisplayName = "Undaload";\n' > "$app/Contents/Resources/es.lproj/InfoPlist.strings"
  # Permisos, clases de archivo y servicios, en los demás idiomas.
  cp -R macos/app/*.lproj "$app/Contents/Resources/"
  if [[ "$instalar" -eq 1 ]]; then
    # Con una identidad estable, los permisos sobreviven a las actualizaciones. Es una copia para este
    # Mac: la identidad lleva el nombre de su dueño.
    if grep -qE 'Apple Development|Developer ID' <<< "$(security find-identity -v -p codesigning)"; then
      scripts/firmar.sh "$app"
    else
      scripts/firmar.sh "$app" --suelta
    fi
    # Al lado y comprobada antes de tocar la que hay. La vieja se aparta a la vista y se borra al final: se corte donde se
    # corte, queda una entera en Aplicaciones, y la próxima vez se empieza por devolverla a su sitio.
    carpeta="${UNDALOAD_APLICACIONES:-/Applications}"
    sitio="$carpeta/Undaload.app" vieja="$carpeta/Undaload (la de antes).app" puesta="$carpeta/.undaload-poniendo.app"
    if ps -axww -o comm= | grep -xF "$sitio/Contents/MacOS/undaload" >/dev/null; then
      printf 'bundle.sh: Undaload está abierta. Ciérrala y vuelve a lanzar esto: no se ha cambiado nada\n' >&2
      exit 1
    fi
    [[ -e "$sitio" || ! -e "$vieja" ]] || mv "$vieja" "$sitio"
    rm -rf "$puesta" "$vieja"
    ditto "$app" "$puesta" && codesign --verify --deep --strict "$puesta" || { rm -rf "$puesta"; exit 1; }
    if [[ -e "$sitio" ]]; then mv "$sitio" "$vieja"; fi
    mv "$puesta" "$sitio" || { if [[ -e "$vieja" ]]; then mv "$vieja" "$sitio"; fi; exit 1; }
    rm -rf "$vieja"
    codesign --verify --deep --strict --verbose=2 "$sitio"
    printf 'instalado: %s\n' "$sitio"
  else
    scripts/firmar.sh "$app" --suelta
  fi
fi
