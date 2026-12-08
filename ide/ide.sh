#!/bin/sh
# Construit l'IDE de l'atelier, lance ses tests, puis l'ouvre.
# Usage : sh ide/ide.sh          construit, cargo test, puis lance l'appli
#         sh ide/ide.sh --test   construit, cargo test, cargo fmt --check, cargo clippy ; sans lancer
set -eu

cd "$(dirname "$0")"

# Même recherche que init.sh : $CARGO, sinon cargo dans le PATH.
cargo=${CARGO:-cargo}

case "${1:-}" in
    "") essai=0 ;;
    --test) essai=1 ;;
    *)
        echo "ide : option inconnue « $1 ». Usage : sh ide/ide.sh [--test]" >&2
        exit 2
        ;;
esac

if ! command -v "$cargo" >/dev/null 2>&1; then
    echo "ide : cargo introuvable (CARGO=${CARGO:-non défini}) : l'installer, voir docs/postes.md" >&2
    exit 1
fi

"$cargo" build --locked
"$cargo" test --locked

if [ "$essai" -eq 1 ]; then
    "$cargo" fmt --check
    "$cargo" clippy --locked --all-targets -- -D warnings
    echo "ide : construit, testé, formaté, sans avertissement clippy"
    exit 0
fi

exec "$cargo" run --locked --quiet
