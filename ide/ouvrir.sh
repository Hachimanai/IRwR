#!/bin/sh
# Ouvre l'IDE de l'atelier sans tests : recompile en release si le code a changé, puis lance.
# Une erreur de compilation s'affiche aussi en notification, pour un lancement depuis le menu.
# --menu : écrit l'entrée « Atelier IRwR » du menu du bureau, qui lance ce script.
set -u

ide=$(cd "$(dirname "$0")" && pwd)
cargo=${CARGO:-cargo}

case "${1:-}" in
    "") ;;
    --menu)
        base=${XDG_DATA_HOME:-$HOME/.local/share}
        dossier=$base/applications
        icone=$base/icons/hicolor/512x512/apps/fr.irwr.atelier.png
        depot=$(dirname "$ide")
        mkdir -p "$dossier" "$(dirname "$icone")"
        ln -sf "$ide/icons/icon.png" "$icone"
        rm -f "$dossier/irwr-atelier.desktop"
        cat >"$dossier/fr.irwr.atelier.desktop" <<FIN
[Desktop Entry]
Type=Application
Name=Atelier IRwR
Comment=IDE de l'atelier de pièces 3D
Exec="$ide/ouvrir.sh"
Path=$depot
Icon=fr.irwr.atelier
StartupWMClass=fr.irwr.atelier
Terminal=false
Categories=Development;
FIN
        if command -v gtk-update-icon-cache >/dev/null 2>&1; then
            gtk-update-icon-cache -f -t "$base/icons/hicolor" >/dev/null 2>&1
        fi
        if command -v kbuildsycoca6 >/dev/null 2>&1; then
            kbuildsycoca6 >/dev/null 2>&1
        fi
        echo "ide : entrée de menu écrite dans $dossier/fr.irwr.atelier.desktop"
        exit 0
        ;;
    *)
        echo "ide : option inconnue « $1 ». Usage : sh ide/ouvrir.sh [--menu]" >&2
        exit 2
        ;;
esac

if ! command -v "$cargo" >/dev/null 2>&1; then
    message="cargo introuvable (CARGO=${CARGO:-non défini}) : l'installer, voir docs/postes.md"
    echo "ide : $message" >&2
    command -v notify-send >/dev/null 2>&1 && notify-send "Atelier IRwR" "$message"
    exit 1
fi

if ! sortie=$(cd "$ide" && "$cargo" build --release --locked --quiet 2>&1); then
    printf '%s\n' "$sortie" >&2
    command -v notify-send >/dev/null 2>&1 &&
        notify-send "Atelier IRwR" "La compilation a échoué : lancer sh ide/ouvrir.sh dans un terminal pour lire l'erreur."
    exit 1
fi

# L'appli trouve le dépôt à partir du dossier courant.
cd "$ide/.."
exec "$ide/target/release/ide"
