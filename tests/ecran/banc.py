"""Données et page du banc d'écran : sorties de référence de `tests/fixtures/contrat/`, réponses
du bouchon de `window.__TAURI__`, et la page servie."""

import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from playwright.sync_api import Page, Response

RACINE = Path(__file__).resolve().parents[2]
UI = RACINE / "ide" / "ui"
CONTRAT = RACINE / "tests" / "fixtures" / "contrat"
BOUCHON = Path(__file__).with_name("bouchon.js")
CONFIGURATION = json.loads((RACINE / "ide" / "tauri.conf.json").read_text(encoding="utf-8"))
# Tauri gèle Object.prototype dans la fenêtre réelle quand la configuration le demande.
GEL = (
    "Object.freeze(Object.prototype);\n"
    if CONFIGURATION["app"]["security"].get("freezePrototype")
    else ""
)


def _lire(dossier: str) -> dict[str, Any]:
    return {
        f.stem: json.loads(f.read_text(encoding="utf-8"))
        for f in sorted((CONTRAT / dossier).glob("*.json"))
    }


# Sorties de référence écrites par cargo test : affichage() par cas, réponses de `preferences`.
AFFICHAGES = {cas: reference["affichage"] for cas, reference in _lire("affichage").items()}
PREFERENCES = _lire("preferences")
SORTIE = "/depot/out"


def atelier(*cas: str) -> dict[str, Any]:
    """Réponse de la commande `atelier` : une pièce par cas de référence, nommée comme lui."""
    return {
        "sortie": SORTIE,
        "pieces": [
            {
                "nom": nom,
                "filiere": "build123d",
                "affichage": AFFICHAGES[nom],
                "lancement": None,
                "cotes": None,
            }
            for nom in cas
        ],
        "ecartes": [],
    }


def reponses_par_defaut() -> dict[str, Any]:
    """Une réponse par commande Tauri ; `None` est le `Ok(())` d'une commande qui ne rend rien."""
    return {
        "atelier": atelier("ok", "en_cours", "echec"),
        "preferences": PREFERENCES["defaut"],
        "generer": None,
        "arreter": None,
        "noter_preferences": None,
    }


@dataclass
class Ecran:
    """La page du banc, les requêtes distantes arrêtées et les erreurs de la page."""

    page: Page
    serveur: str
    distantes: list[str] = field(default_factory=list)
    erreurs: list[str] = field(default_factory=list)

    def ouvrir(self, reponses: dict[str, Any] | None = None) -> Response | None:
        """Charge `index.html` avec le bouchon, qui rend `reponses` telles quelles."""
        bouchon = {"reponses": reponses_par_defaut() if reponses is None else reponses}
        self.page.add_init_script(
            script=f"window.__BOUCHON__ = {json.dumps(bouchon)};\n"
            + BOUCHON.read_text(encoding="utf-8")
            + GEL
        )
        return self.page.goto(f"{self.serveur}/index.html")

