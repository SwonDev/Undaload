#!/usr/bin/env bash
# Los avisos de seguridad de lo que lleva dentro la app: falla si alguno le alcanza, si un paquete se ha retirado o si
# algo viene de un sitio que no es de los nuestros. Lo que ya se ha mirado y no nos alcanza está en `deny.toml`.
#
#   scripts/avisos.sh     # necesita red: baja la lista de avisos de RustSec
set -euo pipefail
cd "$(dirname "$0")/.."
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.101.0}"
command -v cargo-deny >/dev/null || {
  echo "avisos.sh: falta cargo-deny. Se instala con: cargo install --locked cargo-deny" >&2
  exit 1
}
cargo deny --all-features check --allow unmatched-source advisories bans sources
# El programa de las extensiones lleva su propio `Cargo.lock`.
(cd crates/undaload-extension && cargo deny --all-features check --allow advisory-not-detected --allow unmatched-source advisories sources)
