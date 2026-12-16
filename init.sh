#!/bin/sh
# Remet l'atelier en état sur ce poste, sans sudo : outils, environnement, les deux filières, les
# tests. Échoue sans uv ou Blender ; le reste, signalé.
# Usage : sh init.sh
set -eu

cd "$(dirname "$0")"

BLENDER_MINIMUM=4.2

# Tous les outils d'abord, et tous les manques d'un coup, avant les étapes longues.
manque=0

if ! command -v uv >/dev/null 2>&1; then
    echo "init : uv est introuvable. L'installer :" >&2
    echo "  curl -LsSf https://astral.sh/uv/install.sh | sh    (ou le paquet « uv » de la distribution)" >&2
    manque=1
fi

# Même recherche que atelier/blender.py : $BLENDER (chemin ou nom), sinon blender dans le PATH.
blender=${BLENDER:-blender}
if ! command -v "$blender" >/dev/null 2>&1; then
    echo "init : Blender est introuvable (BLENDER=${BLENDER:-non défini}). L'installer :" >&2
    echo "  sudo pacman -S blender    (ou désigner son exécutable par la variable BLENDER)" >&2
    manque=1
else
    version=$("$blender" --version 2>/dev/null | sed -n 's/^Blender \([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n 1)
    if [ -z "$version" ]; then
        echo "init : $blender ne donne pas de version lisible (blender --version)" >&2
        manque=1
    elif [ "$(printf '%s\n%s\n' "$BLENDER_MINIMUM" "$version" | sort -V | head -n 1)" != "$BLENDER_MINIMUM" ]; then
        echo "init : Blender $version trouvé, il faut au moins $BLENDER_MINIMUM" >&2
        manque=1
    else
        echo "init : Blender $version trouvé"
    fi
fi

# Facultatifs : l'IDE de l'atelier (ide/) seul en a besoin ; le travail de pièce s'en passe.
cargo=${CARGO:-cargo}
if command -v "$cargo" >/dev/null 2>&1; then
    echo "init : cargo trouvé ($("$cargo" --version 2>/dev/null || echo "version illisible"))"
else
    echo "init : cargo introuvable (facultatif) : à installer pour l'IDE de l'atelier (ide/),"
    echo "  sudo pacman -S rustup && rustup default stable    (voir docs/postes.md)"
fi
if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists webkit2gtk-4.1; then
    echo "init : WebKitGTK 4.1 trouvé ($(pkg-config --modversion webkit2gtk-4.1))"
else
    echo "init : WebKitGTK 4.1 introuvable (facultatif) : à installer pour l'IDE de l'atelier (ide/),"
    echo "  sudo pacman -S webkit2gtk-4.1    (voir docs/postes.md)"
fi
# Présence seulement : l'IDE cherche claude dans le PATH du shell interactif, pas dans celui-ci.
if command -v claude >/dev/null 2>&1; then
    echo "init : claude trouvé"
else
    echo "init : claude introuvable (facultatif) : à installer pour le terminal des pièces de l'IDE (ide/),"
    echo "  voir docs/postes.md"
fi

if [ "$manque" -ne 0 ]; then
    echo "init : ÉCHEC, outil manquant (voir ci-dessus). Installer puis relancer sh init.sh" >&2
    exit 1
fi

echo "init : environnement Python (uv sync --locked)"
uv sync --locked

# controle <piece> <fichier>... : génère la pièce et vérifie que chaque fichier est là et non vide.
controle() {
    piece=$1
    shift
    echo "init : test de fumée (uv run generer $piece)"
    uv run generer "$piece"
    for fichier in "$@"; do
        if [ ! -s "out/$piece/$fichier" ]; then
            echo "init : out/$piece/$fichier est absent ou vide" >&2
            exit 1
        fi
    done
}

controle eprouvette_jeux eprouvette_jeux.step eprouvette_jeux.stl \
    iso_avant_droite.png iso_avant_gauche.png iso_arriere_droite.png iso_arriere_gauche.png \
    dessus.png dessous.png face.png arriere.png droite.png gauche.png
controle vase_torsade vase_torsade.stl vase_torsade.blend iso_avant_droite.png iso_arriere_gauche.png face.png

echo "init : suite de tests (uv run pytest)"
uv run pytest -q

# Facultatif : sans lui, l'atelier génère tout ; il ne sert qu'à trancher et imprimer.
if command -v bambu-studio >/dev/null 2>&1 || command -v BambuStudio >/dev/null 2>&1 \
    || { command -v flatpak >/dev/null 2>&1 && flatpak info com.bambulab.BambuStudio >/dev/null 2>&1; }; then
    echo "init : Bambu Studio trouvé"
else
    echo "init : Bambu Studio introuvable (facultatif) : à installer pour trancher et imprimer,"
    echo "  flatpak install flathub com.bambulab.BambuStudio"
fi

# Facultatif : sans navigateur de Playwright, le banc d'écran (tests/ecran/) est sauté.
if navigateur=$(uv run python -c '
from playwright.sync_api import Error, sync_playwright
with sync_playwright() as p:
    for nom in ("webkit", "chromium"):
        try:
            getattr(p, nom).launch(timeout=15000).close()
        except Error:
            continue
        print(nom)
        break
    else:
        raise SystemExit(1)
' 2>/dev/null); then
    echo "init : navigateur de Playwright trouvé ($navigateur)"
else
    echo "init : aucun navigateur de Playwright ne démarre (facultatif) : le banc d'écran (tests/ecran/) est sauté,"
    echo "  uv run playwright install chromium    (voir docs/postes.md)"
fi

echo "init : prêt. Générer une pièce : uv run generer <nom>   (sans nom : menu de sélection)"
