#!/bin/sh
# Construit l'IDE de l'atelier, lance ses tests, puis l'ouvre.
# Usage : sh ide/ide.sh          construit, cargo test, puis lance l'appli
#         sh ide/ide.sh --test   construit, cargo test, cargo fmt --check, cargo clippy ; sans lancer
set -eu

cd "$(dirname "$0")"

case "${1:-}" in
    "") essai=0 ;;
    --test) essai=1 ;;
    *)
        echo "ide : option inconnue « $1 ». Usage : sh ide/ide.sh [--test]" >&2
        exit 2
        ;;
esac

cargo build --locked
cargo test --locked

if [ "$essai" -eq 1 ]; then
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    echo "ide : construit, testé, formaté, sans avertissement clippy"
    exit 0
fi

exec ./target/debug/ide
