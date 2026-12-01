#!/usr/bin/env bash
# Met à jour infra sur cette machine : récupère, compile, relance.
set -euo pipefail
REPO="$(dirname "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")")"
cd "$REPO"
avant="$(git rev-parse --short HEAD)"
"${GIT:-git}" pull -q --ff-only
cargo build --release --locked --quiet
systemctl --user restart infra
echo "infra : $avant -> $(git rev-parse --short HEAD), relancé"
