#!/usr/bin/env bash
# Prepara en una carpeta lo que necesita `banco.py`: la red compilada, un Python con libtorrent, qBittorrent sin
# interfaz, rTorrent, un servidor con HTTP/2 y el mando de Undaload. Los programas de la persona no se tocan.
#   scripts/banco/preparar.sh CARPETA [NOMBRE_DEL_MANDO]
set -euo pipefail
taller="$(mkdir -p "$1" && cd "$1" && pwd)"
nombre="${2:-undaload}"
cd "$(dirname "$0")/../.."
caddy_version=2.11.9
caddy_huella=166a8fdd183dc597ebe3a12d71e2e8eb313ab673ae8d3e286cb92bb0078d04233c23347543f7d7e8285b44136416e6718b0d106afe973de8ede4d81b6809c6bb
rt_version=0.16.31
qb_version=5.2.3
qb_huella=7573621859da7287ba708378ea9f5eb12f30962a1a7c28eba5f44ecf8c4c114c
lt_huella=892cb75c06318e2420de0faf9f63a908069d3d237676e2459fd30abe0cb3b1bf

rustc --edition 2024 -O scripts/banco/red.rs -o "$taller/red"

[[ -x "$taller/env/bin/python" ]] || {
  uv venv -q --python 3.12 "$taller/env"
  uv pip install -q --python "$taller/env/bin/python" libtorrent==2.1.3
}

# Sin interfaz: el de macOS enseña su icono aunque se abra como app de fondo. No lo dan compilado, así que se hace
# con el mismo libtorrent que lleva el suyo. Necesita conda, cmake y ninja; todo queda en la carpeta.
[[ -x "$taller/qbittorrent-nox" ]] || (
  set -e
  raiz="$taller/nox" lt_version=2.0.13
  export CONDA_PKGS_DIRS="$raiz/pkgs"
  mkdir -p "$raiz" && cd "$raiz"
  curl -fsSL -o qb.tar.xz "https://github.com/qbittorrent/qBittorrent/releases/download/release-$qb_version/qbittorrent-$qb_version.tar.xz"
  curl -fsSL -o lt.tar.gz "https://github.com/arvidn/libtorrent/releases/download/v$lt_version/libtorrent-rasterbar-$lt_version.tar.gz"
  printf '%s  %s\n' "$qb_huella" qb.tar.xz "$lt_huella" lt.tar.gz | shasum -a 256 -c -
  tar xf qb.tar.xz && tar xf lt.tar.gz
  conda create -y -q -p "$raiz/env" --override-channels -c conda-forge qt6-main libboost-devel openssl zlib
  export PATH="$raiz/env/bin:$PATH"
  comun=(-G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64)
  cmake "${comun[@]}" -S "libtorrent-rasterbar-$lt_version" -B lt -DCMAKE_CXX_STANDARD=20 -DBUILD_SHARED_LIBS=OFF \
    -DCMAKE_PREFIX_PATH="$raiz/env" -DCMAKE_INSTALL_PREFIX="$raiz/raiz"
  cmake --build lt -j 4 --target install
  cmake "${comun[@]}" -S "qbittorrent-$qb_version" -B qb -DGUI=OFF -DCMAKE_PREFIX_PATH="$raiz/raiz;$raiz/env" \
    -DCMAKE_BUILD_RPATH="$raiz/env/lib"
  cmake --build qb -j 4
  cp "$(find qb -type f -name qbittorrent-nox -perm +111 | head -n 1)" "$taller/"
) >"$taller/qbittorrent.log" 2>&1 || echo "sin qBittorrent: mira $taller/qbittorrent.log" >&2

# Su huella es la que publican con él.
[[ -x "$taller/caddy/bin/caddy" ]] || {
  mkdir -p "$taller/caddy/bin"
  curl -fsSL -o "$taller/caddy/c.tar.gz" \
    "https://github.com/caddyserver/caddy/releases/download/v$caddy_version/caddy_${caddy_version}_mac_arm64.tar.gz"
  echo "$caddy_huella  $taller/caddy/c.tar.gz" | shasum -a 512 -c - >/dev/null
  tar xzf "$taller/caddy/c.tar.gz" -C "$taller/caddy/bin"
  rm "$taller/caddy/c.tar.gz"
}

# No lo dan compilado. Necesita `brew install autoconf automake libtool pkg-config openssl@3 curl`.
[[ -x "$taller/rtorrent/bin/rtorrent" ]] || (
  raiz="$taller/rtorrent" casa="$(brew --prefix)"
  export LIBTOOLIZE=glibtoolize PKG_CONFIG_PATH="$raiz/lib/pkgconfig:$casa/opt/openssl@3/lib/pkgconfig:$casa/opt/curl/lib/pkgconfig"
  for parte in libtorrent rtorrent; do
    git clone -q --depth 1 -b "v$rt_version" "https://github.com/rakshasa/$parte" "$taller/fuente-$parte"
    cd "$taller/fuente-$parte"
    autoreconf -fi
    if [[ $parte == rtorrent ]]; then ./configure --prefix="$raiz" --with-xmlrpc-tinyxml2; else ./configure --prefix="$raiz"; fi
    make -j4 && make install
  done
) >"$taller/rtorrent.log" 2>&1 || echo "sin rTorrent: mira $taller/rtorrent.log" >&2

mando="$(cargo test --release -p undaload-engines --lib --no-run --message-format=json |
  python3 -I -c 'import json, sys
for l in sys.stdin:
    d = json.loads(l)
    if d.get("executable") and d["target"]["name"] == "undaload_engines": print(d["executable"])' | tail -n 1)"
cp "$mando" "$taller/$nombre"
echo "listo: $taller/$nombre"
