#!/usr/bin/env bash
# Build this repository's website (Moonkale + Sophia vaults) with MathStruct's shared Quartz
# (https://github.com/MathStruct/quartz: Quartz plus the plugins and fixes all MathStruct sites
# share). Needs git and Node >= 22.
#
#   site/build.sh            # -> site/public/
#   site/build.sh --serve    # live preview on http://localhost:8080, rebuilt as you edit
#
# The shared Quartz is cloned into site/.quartz/ (gitignored) and moved to QUARTZ_REF on every
# build. `markdown/sophia` is linked to `../sophia` only for the duration of the build so
# Moonkale's root routes stay unchanged while Obsidian at the repo root sees each note once.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CONTENT="$HERE/../markdown"
QUARTZ_REF="${QUARTZ_REF:-main}"

cleanup_link() {
  if [[ -L "$CONTENT/sophia" ]]; then
    rm -f "$CONTENT/sophia"
  fi
}
trap cleanup_link EXIT INT TERM
ln -sfn ../sophia "$CONTENT/sophia"

ENGINE="${QUARTZ_DIR:-$HERE/.quartz}"
if [[ -z "${QUARTZ_DIR:-}" ]]; then
  [[ -d "$ENGINE/.git" ]] || git clone -q --depth 1 https://github.com/MathStruct/quartz.git "$ENGINE"
  if git -C "$ENGINE" fetch -q --depth 1 origin "$QUARTZ_REF"; then
    git -C "$ENGINE" checkout -q -f --detach FETCH_HEAD
  else
    echo ">> offline: building with site/.quartz as it is ($(git -C "$ENGINE" rev-parse --short HEAD))"
  fi
fi
"$ENGINE/mathstruct/site.sh" "$HERE" "$CONTENT" "$@"
