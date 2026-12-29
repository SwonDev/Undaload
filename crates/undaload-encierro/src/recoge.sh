# Espera a que acabe una prueba, acabe como acabe, y recoge lo suyo: la carpeta $SUYA de $EN, que es la de número $CUAL, y
# la que tenga con ese nombre en /private/tmp. Quien lo lanza deja abierta la entrada; al morir, macOS la cierra.
#
# No puede tocar nada de fuera. Solo vale un nombre con su forma entera; se entra en la carpeta, se comprueba que es la que
# era y se borra desde dentro, sin rutas que alguien pueda cambiar por otras, sin seguir enlaces y sin pasar a otro disco.
set -u
discos=$(echo /dev/disk*)
read -r _

es_una() {
    [ "$(/bin/expr "$1" : 'undaload-p[0-9][0-9]*-[0-9a-f]\{16\}$')" -gt 0 ]
}

# Los discos montados en esa carpeta y los que salen de una imagen que esté, o estuviera, en ella.
suelta() {
    es_una "$2" || return 0
    /sbin/mount | while read -r disco _ donde; do
        case $disco in /dev/disk*) ;; *) continue ;; esac
        case $donde in "$1/$2/"*) /usr/bin/hdiutil detach -force "$disco" ;; esac
    done
    de_aqui=
    /usr/bin/hdiutil info | while read -r que _ cual; do
        case $que in
            image-path)
                case $cual in "$1/$2/"* | "${1#/private}/$2/"*) de_aqui=1 ;; *) de_aqui= ;; esac
                ;;
            /dev/disk*)
                [ -z "$de_aqui" ] || /usr/bin/hdiutil detach -force "$que"
                de_aqui=
                ;;
        esac
    done
}

# $1, la carpeta en la que está, sin enlaces; $2, su nombre; $3, su número, si se sabe.
tira() (
    es_una "$2" || exit 0
    cd -P "$1" && [ "$(pwd -P)" = "$1" ] || exit 0
    [ -d "./$2" ] && [ ! -L "./$2" ] && [ -O "./$2" ] || exit 0
    /bin/chmod -h u+rwx "./$2"
    cd -P "./$2" && [ "$(pwd -P)" = "$1/$2" ] || exit 0
    [ -z "$3" ] || [ "$(/usr/bin/stat -f %d:%i .)" = "$3" ] || exit 0
    # Un proceso que aún escribe tarda un poco en morir.
    for _ in 1 2 3 4 5; do
        /usr/bin/find -Px . -mindepth 1 -delete
        [ -n "$(/bin/ls -A .)" ] || break
        # Carpetas cerradas. A los archivos no se les toca el permiso: el mismo puede estar también fuera, con otro nombre.
        /usr/bin/find -Px . -type d -exec /bin/sh -c \
            '/usr/bin/chflags nouchg "$1"; /bin/chmod -N "$1"; /bin/chmod u+rwx "$1"' _ {} \;
        /usr/bin/find -Px . -type f -links 1 -flags +uchg -exec /usr/bin/chflags nouchg {} \;
        /usr/bin/find -Px . -mindepth 1 -delete
        [ -n "$(/bin/ls -A .)" ] || break
        /bin/sleep 1
    done
    # Solo quita una vacía.
    cd .. && [ "$(pwd -P)" = "$1" ] && /bin/rmdir "./$2"
)

if [ "$(echo /dev/disk*)" != "$discos" ]; then
    suelta "$EN" "$SUYA"
fi
tira "$EN" "$SUYA" "$CUAL"
tira /private/tmp "$SUYA" ""

# Las de otras que se quedaron sin nadie que recogiera, como al apagar el Mac a mitad. Si su número lo tiene ahora otro
# proceso, se queda para otra vez. Las de hace menos de una hora las está recogiendo el suyo: con muchas pruebas cortas
# seguidas, todos querrían recoger las de todos.
for en in "$EN" /private/tmp; do
    # Una sola búsqueda por sitio: una por carpeta serían cientos de procesos cada vez que acaba una prueba.
    /usr/bin/find "$en" -maxdepth 1 -type d -name 'undaload-p[0-9]*' -mmin +60 2>/dev/null |
        while IFS= read -r otra; do
            nombre=${otra##*/}
            es_una "$nombre" && [ -d "$otra" ] && [ ! -L "$otra" ] || continue
            numero=${nombre#undaload-p}
            kill -0 "${numero%%-*}" 2>/dev/null && continue
            suelta "$en" "$nombre"
            tira "$en" "$nombre" ""
        done
done
