#!/usr/bin/env bash
# Build this repository's website (Moonkale + Sophia vaults) with icosahedrite, the engine all MathStruct
# sites share (https://github.com/MathStruct/Icosahedrite). Needs git and Node >= 22.18.
#
#   site/build.sh            # -> site/public/
#   site/build.sh --serve    # live preview on http://localhost:8080, rebuilt as you edit
#
# The engine is cloned into site/.quartz/ (gitignored) and moved to ICOSAHEDRITE_REF on every
# build. `markdown/sophia` is linked to `../sophia` only for the duration of the build so
# Moonkale's root routes stay unchanged while Obsidian at the repo root sees each note once.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CONTENT="$HERE/../markdown"
# A commit, not `main`: the deploy job may write to this repository, so what it runs changes with
# a commit here (#55). To take a newer engine, put a newer commit of its `main`.
ICOSAHEDRITE_REF="${ICOSAHEDRITE_REF:-dd06320702b8bf0261533730ea9dd998e91d88d0}"

cleanup_link() {
  if [[ -L "$CONTENT/sophia" ]]; then
    rm -f "$CONTENT/sophia"
  fi
}
trap cleanup_link EXIT INT TERM
ln -sfn ../sophia "$CONTENT/sophia"

ENGINE="${ICOSAHEDRITE_DIR:-$HERE/.quartz}"
if [[ -z "${ICOSAHEDRITE_DIR:-}" ]]; then
  [[ -d "$ENGINE/.git" ]] || git clone -q --depth 1 https://github.com/MathStruct/Icosahedrite.git "$ENGINE"
  if git -C "$ENGINE" fetch -q --depth 1 origin "$ICOSAHEDRITE_REF"; then
    git -C "$ENGINE" checkout -q -f --detach FETCH_HEAD
  else
    echo ">> offline: building with site/.quartz as it is ($(git -C "$ENGINE" rev-parse --short HEAD))"
  fi
fi
"$ENGINE/mathstruct/site.sh" "$HERE" "$CONTENT" "$@"
