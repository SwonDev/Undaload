#!/usr/bin/env bash
# Compila lo que va dentro de la app y solo se puede escribir en Swift: las acciones de Atajos, el widget y el
# control, la extensión de Safari, el puente con WidgetKit y el programa que oye y traduce.
#
#   scripts/piezas.sh DESTINO   # deja ahí Extensions/, PlugIns/, MacOS/ y puente/, sin firmar
#
# Va antes que la app: lo de puente/ se enlaza dentro de ella, y en puente/busca está lo que hay que decirle a `cargo`.
#
# Con el compilador y no con `xcodebuild`, que al construir una app la da de alta en el Mac y con ella sus
# extensiones, y que pediría a la cuenta de Apple un perfil que aquí no hace falta.
set -euo pipefail
cd "$(dirname "$0")/.."
destino="${1:?falta la carpeta de destino}"
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
no() { printf 'piezas.sh: %s\n' "$*" >&2; exit 1; }
xcrun -f appintentsmetadataprocessor >/dev/null 2>&1 || no "hace falta Xcode, no solo sus herramientas"

sdk=$(xcrun --sdk macosx --show-sdk-path)
xcode=$(xcodebuild -version | awk '/Build version/ {print $3}')
arquitectura="${ARQUITECTURA:-$(uname -m)}"
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
obra=$(mktemp -d)
trap 'rm -rf "$obra"' EXIT
rm -rf "$destino"
mkdir -p "$destino"/{Extensions,PlugIns,MacOS,puente}
destino=$(cd "$destino" && pwd)

# Lo que App Intents saca del código al compilar; es la lista que trae Xcode.
printf '%s' '["AnyResolverProviding","AppEntity","AppEnum","AppExtension","AppIntent","AppIntentsPackage","AppShortcutProviding","AppShortcutsProvider","DynamicOptionsProvider","EntityQuery","ExtensionPointDefining","IntentValueQuery","Resolver","TransientEntity","_AssistantIntentsProvider","_GenerativeFunctionExtractable","_IntentValueRepresentable"]' >"$obra/protocolos.json"

# compilar MODULO SALIDA MACOS ARCHIVOS… [-- MÁS]
compilar() {
  local modulo="$1" salida="$2" macos="$3" fuentes=() mas=()
  shift 3
  while [[ $# -gt 0 && "$1" != -- ]]; do fuentes+=("$PWD/$1"); shift; done
  [[ $# -eq 0 ]] || { shift; mas=("$@"); }
  mkdir -p "$obra/$modulo"
  # El nombre de la carpeta de quien compila no puede acabar dentro.
  (cd "$obra/$modulo" && xcrun --sdk macosx swiftc -O -wmo -swift-version 6 -parse-as-library \
    -module-name "$modulo" -target "$arquitectura-apple-macos$macos" -sdk "$sdk" \
    -file-prefix-map "$PWD=/undaload" -file-prefix-map "$OLDPWD=/undaload" -gnone \
    -application-extension -warnings-as-errors -Wwarning DeprecatedDeclaration \
    -emit-const-values-path "$obra/$modulo/$modulo.swiftconstvalues" \
    -Xfrontend -const-gather-protocols-file -Xfrontend "$obra/protocolos.json" \
    ${mas[@]+"${mas[@]}"} -Xlinker -dead_strip -o "$salida" "${fuentes[@]}")
  strip -x "$salida"
  printf '%s\n' "${fuentes[@]}" >"$obra/$modulo/fuentes"
  printf '%s\n' "$obra/$modulo/$modulo.swiftconstvalues" >"$obra/$modulo/valores"
}

# intenciones MODULO PAQUETE MACOS: la ficha con la que macOS sabe qué acciones hay sin ejecutar nada.
intenciones() {
  xcrun appintentsmetadataprocessor --output "$2/Contents/Resources" --toolchain-dir "$DEVELOPER_DIR/Toolchains/XcodeDefault.xctoolchain" \
    --module-name "$1" --sdk-root "$sdk" --xcode-version "$xcode" --platform-family macOS --deployment-target "$3" \
    --target-triple "$arquitectura-apple-macos$3" --source-file-list "$obra/$1/fuentes" \
    --swift-const-vals-list "$obra/$1/valores" --force --quiet-warnings >"$obra/$1/ficha.log" 2>&1 ||
    { cat "$obra/$1/ficha.log" >&2; no "no sale la ficha de $1"; }
  [[ -s "$2/Contents/Resources/Metadata.appintents/extract.actionsdata" ]] || { cat "$obra/$1/ficha.log" >&2; no "$1 se queda sin acciones"; }
}

# paquete MODULO CARPETA MACOS NOMBRE
paquete() {
  local raiz="$destino/$2/$1.appex"
  mkdir -p "$raiz/Contents/MacOS" "$raiz/Contents/Resources"
  cp "macos/$(tr '[:upper:]' '[:lower:]' <<<"$1")/Info.plist" "$raiz/Contents/Info.plist"
  local plist="$raiz/Contents/Info.plist"
  /usr/libexec/PlistBuddy -c "Add :CFBundleExecutable string $1" -c "Add :CFBundleName string $1" \
    -c "Add :CFBundleDisplayName string $4" -c "Add :CFBundlePackageType string XPC!" \
    -c "Add :CFBundleInfoDictionaryVersion string 6.0" -c "Add :CFBundleDevelopmentRegion string es" \
    -c "Add :CFBundleShortVersionString string $version" -c "Add :CFBundleVersion string $version" \
    -c "Add :CFBundleSupportedPlatforms array" -c "Add :CFBundleSupportedPlatforms:0 string MacOSX" \
    -c "Add :LSMinimumSystemVersion string $3" "$plist"
  plutil -lint "$plist" >/dev/null
  # Sin el idioma, macOS trata los textos como inglés.
  mkdir -p "$raiz/Contents/Resources/es.lproj"
  printf 'CFBundleDisplayName = "%s";\n' "$4" >"$raiz/Contents/Resources/es.lproj/InfoPlist.strings"
  # Los demás idiomas: el español de cada texto es su clave.
  cp -R macos/textos/*.lproj "$raiz/Contents/Resources/"
}

comun=(macos/comun/Canal.swift macos/comun/Idioma.swift macos/comun/Pausa.swift)
extension=(-Xlinker -e -Xlinker _NSExtensionMain)

paquete Atajos Extensions 13.0 Undaload
compilar Atajos "$destino/Extensions/Atajos.appex/Contents/MacOS/Atajos" 13.0 "${comun[@]}" macos/atajos/Atajos.swift \
  -- "${extension[@]}"
intenciones Atajos "$destino/Extensions/Atajos.appex" 13.0

paquete Panel PlugIns 14.0 Undaload
compilar Panel "$destino/PlugIns/Panel.appex/Contents/MacOS/Panel" 14.0 "${comun[@]}" macos/comun/Estado.swift macos/panel/Panel.swift \
  -- "${extension[@]}" -D PANEL
intenciones Panel "$destino/PlugIns/Panel.appex" 14.0

paquete Safari PlugIns 13.0 Undaload
# La extensión es la misma que la de los demás navegadores, con su ficha.
cp macos/navegador/{coger,enlaces,fondo,mirar,opciones,panel,textos}.js macos/navegador/{fondo.html,opciones.html,panel.html,panel.css} "$destino/PlugIns/Safari.appex/Contents/Resources/"
cp -R macos/navegador/iconos "$destino/PlugIns/Safari.appex/Contents/Resources/iconos"
cp -R macos/navegador/_locales "$destino/PlugIns/Safari.appex/Contents/Resources/_locales"
cp macos/navegador/manifest.safari.json "$destino/PlugIns/Safari.appex/Contents/Resources/manifest.json"
compilar Safari "$destino/PlugIns/Safari.appex/Contents/MacOS/Safari" 13.0 macos/comun/Canal.swift macos/safari/Safari.swift \
  -- "${extension[@]}" -framework SafariServices

# Se enlaza dentro de la app: una biblioteca aparte la obligaría a admitir también las de cualquiera.
(cd "$obra" && xcrun --sdk macosx swiftc -O -wmo -swift-version 6 -parse-as-library -module-name Puente \
  -target "$arquitectura-apple-macos13.0" -sdk "$sdk" -file-prefix-map "$PWD=/undaload" -file-prefix-map "$OLDPWD=/undaload" -gnone \
  -application-extension -warnings-as-errors -emit-object -o Puente.o "$OLDPWD/macos/puente/Puente.swift")
xcrun libtool -static -o "$destino/puente/libUndaloadPuente.a" "$obra/Puente.o"
printf '%s' "$destino/puente:$sdk/usr/lib/swift:$DEVELOPER_DIR/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/macosx" >"$destino/puente/busca"

# Aparte y no en el puente: lo que usa no está antes de macOS 26, y la app la abre también en los de antes.
compilar Lengua "$destino/MacOS/undaload-lengua" 26.0 macos/lengua/Lengua.swift
