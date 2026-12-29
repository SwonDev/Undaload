#!/usr/bin/env bash
# Lo prepara todo, mide todo contra todos y enseña el resumen. Se puede cortar: al repetirlo sigue por donde iba.
#   scripts/banco/todo.sh CARPETA [opciones de banco.py…]
# Tarda un par de horas; `--casos` y `--pasadas` lo acortan. Mientras mide, no uses el Mac para otra cosa.
set -euo pipefail
aqui="$(cd "$(dirname "$0")" && pwd)"
taller="$(mkdir -p "$1" && cd "$1" && pwd)"
shift
[[ -x "$taller/undaload" ]] || "$aqui/preparar.sh" "$taller"
cd "$aqui"
otros=()
[[ -x "$taller/qbittorrent-nox" ]] && otros+=(--qbittorrent "$taller/qbittorrent-nox")
[[ -x "$taller/rtorrent/bin/rtorrent" ]] && otros+=(--rtorrent "$taller/rtorrent/bin/rtorrent")
exec "$taller/env/bin/python" -W ignore -I banco.py --taller "$taller/medidas" --red "$taller/red" \
  --undaload "Undaload=$taller/undaload" ${otros[@]+"${otros[@]}"} \
  --minutos 600 --pasadas 3 --tope 300 "$@"
