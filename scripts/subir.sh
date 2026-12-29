#!/usr/bin/env bash
# Sube a GitHub la versión que dejó lista `scripts/publicar.sh`. Pregunta antes: en cuanto termina, la
# reciben todos los que tengan la app.
#
#   scripts/subir.sh VERSION              # lo sube y lo publica
#   scripts/subir.sh VERSION --borrador   # lo sube y para: aún no lo ve nadie
#   scripts/subir.sh VERSION --publicar   # publica ese borrador, si es lo que hay aquí
set -euo pipefail
cd "$(dirname "$0")/.."
version="${1:?falta la versión}"
carpeta="publicado/$version" parte="${2:-todo}"
repositorio=$(sed -n 's/^pub const REPOSITORIO: &str = "\(.*\)";/\1/p' crates/undaload-actualizar/src/origen.rs)

no() { printf 'subir.sh: %s\n' "$*" >&2; exit 1; }
[[ "$parte" =~ ^(todo|--borrador|--publicar)$ ]] || no "no sé qué es «${parte}»"
[[ -n "$repositorio" ]] || no "falta el repositorio en crates/undaload-actualizar/src/origen.rs"
[[ -f "$carpeta/undaload.json" ]] || no "no está $carpeta: antes, scripts/publicar.sh"
cuantas=$(grep -E '^[0-9a-fA-F]{64}$' crates/undaload-actualizar/src/claves.txt | sort -u | wc -l || true)
[[ "$cuantas" -ge 2 ]] || no "faltan claves en claves.txt: quien la baje no se pondría al día"
[[ -z "$(git status --porcelain)" ]] || no "hay cambios sin guardar: lo publicado no sería este código"
[[ "$(git ls-remote "https://github.com/$repositorio.git" refs/heads/main | cut -f1)" == "$(git rev-parse HEAD)" ]] ||
  no "el código no está subido: antes, git push origin main"
(cd "$carpeta" && shasum -a 256 -c --quiet SHA256SUMS) || no "algo ha cambiado desde que se preparó"
# `publicado/` no está en el repositorio y las notas se pueden haber retocado.
cmp -s "$carpeta/notas.md" "docs/novedades/$version.md" || no "las notas no son las de docs/novedades/$version.md"
command -v gh >/dev/null || no "falta gh, la orden de GitHub"
# Un número se usa una vez, aunque se retirara: quien ya vio aquella no aceptaría otra con el mismo.
grep -qxF "$version" scripts/publicadas.txt && no "la $version ya se publicó: hace falta otro número"
if gh api "repos/$repositorio/git/ref/tags/v$version" >/dev/null 2>&1; then
  no "en GitHub ya hay una v$version: hace falta otro número"
fi

printf 'Undaload %s irá a github.com/%s y se instalará sola en todos los Mac que la tengan.\n\n' "$version" "$repositorio"
cat "$carpeta/notas.md"
printf '\nEscribe la versión para confirmar: '
read -r dicho
[[ "$dicho" == "$version" ]] || no "no se ha subido nada"

if [[ "$parte" == --publicar ]]; then
  # Lo que se va a publicar tiene que ser esto mismo, archivo por archivo.
  [[ "$(gh release view "v$version" --repo "$repositorio" --json isDraft --jq .isDraft)" == true ]] || no "no hay un borrador de la $version"
  bajado=$(mktemp -d)
  trap 'rm -rf "$bajado"' EXIT
  gh release download "v$version" --repo "$repositorio" --dir "$bajado"
  diff <(cd "$bajado" && shasum -a 256 -- * | sort -k2) <(cd "$carpeta" && shasum -a 256 -- *.dmg *.tar.zst SHA256SUMS LICENCIAS-DE-TERCEROS.txt undaload.json | sort -k2) >/dev/null ||
    no "el borrador no es lo que hay en $carpeta"
else
# En borrador hasta que esté todo: `latest` no puede apuntar a una versión a la que le falta el paquete.
gh release create "v$version" --repo "$repositorio" --draft --title "Undaload $version" \
  --notes-file "$carpeta/notas.md" --target "$(git rev-parse HEAD)" \
  "$carpeta"/*.dmg "$carpeta"/*.tar.zst "$carpeta"/SHA256SUMS "$carpeta"/LICENCIAS-DE-TERCEROS.txt
gh release upload "v$version" --repo "$repositorio" "$carpeta/undaload.json"
[[ "$parte" != --borrador ]] || { printf 'En borrador. Para publicarla: scripts/subir.sh %s --publicar\n' "$version"; exit; }
fi
# Antes de que la vea nadie: si algo se corta después, el número ya cuenta como usado.
printf '%s\n' "$version" >>scripts/publicadas.txt
gh release edit "v$version" --repo "$repositorio" --draft=false --latest
printf 'Publicada.\n'
