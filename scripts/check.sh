#!/usr/bin/env bash
# Comprobación local de Undaload: fmt + licencias + iconos + clippy + pruebas, vigiladas para que no
# molesten a quien usa este Mac.
#
# El rev de `dev` de rune (crates/rune/README.md, «Depending on Rune») usa overrides
# `default-features` en sus manifiestos de workspace, que cargo 1.98 rechaza en edition 2024:
# se necesita cargo ≥ 1.99. `RUSTUP_TOOLCHAIN=1.101.0` pinnea el toolchain (instalar con
# `rustup toolchain install 1.101.0 --component clippy --component rustfmt` si falta).
#
# Compila con cuatro trabajos a la vez para no agotar la memoria. Se cambia con `CARGO_BUILD_JOBS`.
set -euo pipefail
cd "$(dirname "$0")/.."

# La puerta las recorre todas, aunque quien la lance estuviera mirando solo las suyas.
unset UNDALOAD_ESCENA

export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

destino="${CARGO_TARGET_DIR:-target}"
mkdir -p "$destino"
vigilar="$destino/vigilar-pruebas"
if [[ ! -x "$vigilar" || scripts/vigilar_pruebas.swift -nt "$vigilar" ]]; then
  xcrun swiftc -O scripts/vigilar_pruebas.swift -o "$vigilar"
fi

cargo fmt --all --check
# Falla con una licencia que no esté admitida en `licencias/about.toml` o si la lista que enseña
# Ajustes no es la de este `Cargo.lock`; se rehace con `scripts/licencias.py`.
scripts/licencias.py --comprobar
# Falla si un icono o la marca no son los que dibuja el guion.
scripts/icono.py --comprobar
scripts/delfin.py --comprobar
# Falla con una función pública que solo llaman las pruebas: o sobra, o se ha quedado sin enchufar.
scripts/sin_usar.py --comprobar
# Lo que entiende la extensión de los navegadores, que no es de Rust. Verla en uno (`navegador.prueba.mjs`) pide
# Chromium, y `probar-piezas.sh`, la cuenta de Apple de este Mac: esas dos se pasan a mano.
node --test macos/navegador/{enlaces,coger,textos}.prueba.mjs
cargo clippy --workspace --all-targets -- -D warnings
# El programa de las extensiones va aparte, con su `Cargo.lock`; las pruebas de su encierro lo necesitan compilado.
(cd crates/undaload-extension && cargo fmt --check && CARGO_TARGET_DIR="$(cd ../.. && cd "$destino" && pwd)/extension" cargo clippy --locked --release -- -D warnings &&
  CARGO_TARGET_DIR="$(cd ../.. && cd "$destino" && pwd)/extension" cargo build --locked --release)
UNDALOAD_EXTENSION="$(cd "$destino" && pwd)/extension/release/undaload-extension"
export UNDALOAD_EXTENSION
# Se compila fuera de la vigilancia: solo interesa lo que hacen las pruebas.
cargo test --workspace --no-run
# Las pruebas van con otra carpeta personal: se les dice dónde está el 7-Zip de la app, que es el que sabe RAR.
siete="$HOME/Library/Application Support/Undaload/7zz/7zz"
[[ -x "$siete" ]] && export UNDALOAD_7ZZ="${UNDALOAD_7ZZ:-$siete}"
# Una prueba que no puede hacerse en este Mac (sin 7-Zip, sin ClamAV) es un fallo, y no un verde.
export UNDALOAD_SIN_SALTOS=1
# Falla si una prueba escucha fuera de 127.0.0.1, sale en el Dock, usa el sonido o deja algo en la
# Papelera, en Descargas o en los datos de la app.
# Sin pararse en la primera que falle: así se arreglan todas de una vez.
"$vigilar" cargo test --workspace --no-fail-fast
