#!/usr/bin/env bash
# Con Undaload ya instalada, comprueba que macOS ha cargado lo que lleva dentro y dice qué queda por mirar a mano.
#
#   scripts/bundle.sh --instalar && scripts/comprobar-macos.sh
#
# Solo lee: no añade widgets, atajos ni extensiones. Eso lo hace quien usa el Mac, con los pasos del final.
set -uo pipefail
app="${1:-/Applications/Undaload.app}"
mal=0
mira() { if [[ "$2" == 0 ]]; then printf 'bien  %s\n' "$1"; else printf 'MAL   %s\n' "$1"; mal=1; fi; }
tiene() { grep -q -- "$1" <<<"$2"; echo $?; }

[[ -d "$app" ]] || { printf 'comprobar-macos.sh: no está %s\n' "$app" >&2; exit 2; }
codesign --verify --deep --strict "$app" 2>/dev/null
mira "la firma estricta pasa" $?
mira "va con el modo reforzado: nadie mete código en ella" "$(tiene 'flags=.*runtime' "$(codesign -dv "$app" 2>&1)")"
declare -a piezas=(Extensions/Atajos PlugIns/Panel PlugIns/Safari)
for p in "${piezas[@]}"; do
  codesign --verify --strict "$app/Contents/$p.appex" 2>/dev/null
  mira "firma de $(basename "$p")" $?
  permisos=$(codesign -d --entitlements - --xml "$app/Contents/$p.appex" 2>/dev/null)
  mira "$(basename "$p") va en su caja de arena" "$(tiene 'com.apple.security.app-sandbox' "$permisos")"
done
# Ninguna lleva un permiso que pida perfil, y con él la cuenta de pago.
if [[ -n "$(find "$app" -name embedded.provisionprofile)" ]]; then mira "no hace falta ningún perfil de Apple" 1; else mira "no hace falta ningún perfil de Apple" 0; fi

dadas=$(pluginkit -m -v 2>/dev/null)
for id in atajos panel safari; do mira "macOS conoce es.undaload.app.$id" "$(tiene "es.undaload.app.$id" "$dadas")"; done

fuera="$HOME/Library/Application Support/Undaload/fuera"
if pgrep -x undaload >/dev/null; then
  [[ -s "$fuera/canal.json" && "$(stat -f %Lp "$fuera/canal.json")" == 600 ]]
  mira "el canal está abierto y solo lo lee su dueño" $?
  [[ -s "$fuera/estado.json" ]]
  mira "el widget tiene qué enseñar" $?
else
  printf -- '--    Undaload no está abierta: ábrela y repite para mirar el canal\n'
fi

cat <<'PASOS'

A mano, con la app abierta y algo bajando (Sintel o una imagen de Ubuntu):

 1. Atajos: nuevo atajo, busca «Undaload». Salen siete acciones. Prueba «Qué se está descargando» y «Pausar las descargas».
    Con la app cerrada, «Buscar en Undaload» la abre. Para ver la confirmación, automatiza «Añadir un enlace» y no
    toques el Mac dos minutos: pregunta antes, y sin un sí no baja nada.
 2. Siri: di el nombre que le hayas puesto a un atajo.
 3. Spotlight: busca algo de tu Biblioteca. Sale con su portada y al elegirlo se abre. Tíralo a la Papelera y deja de
    salir. Apágalo en Ajustes › En el Mac, y no sale nada. Lo de adultos no sale en ningún caso.
 4. Widget: botón derecho en el escritorio, «Editar widgets», Undaload. Pausa desde él. Cierra la app: lo dice.
    El grande enseña además qué sale hoy de lo que sigues.
 5. Centro de control: «Editar controles», Undaload. Son tres: pausa y sigue, modo tranquilo y búsqueda privada.
 6. Navegador: Ajustes › En el Mac › Desde el navegador, «Conectar» y los pasos. Botón derecho en un magnet, un .torrent y un vídeo.
 7. Safari: Ajustes de Safari › Extensiones, marca Undaload. Si no sale, Desarrollador › «Permitir extensiones no firmadas».
 8. Icono de la barra de menús: enciéndelo en Ajustes y suelta en él un enlace desde el navegador.

Para dejarlo como estaba: quita el widget y el control, desmarca la extensión en Safari, «Desconectar» en Ajustes y quita
la extensión en el navegador.
PASOS
exit $mal
