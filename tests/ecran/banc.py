"""Données et page du banc d'écran : sorties de référence de `tests/fixtures/contrat/`, réponses
du bouchon de `window.__TAURI__`, et la page servie."""

import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import pytest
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


# Sorties de référence écrites par cargo test : affichage() par cas, réponses de `preferences`,
# enveloppe de la réponse `atelier`.
AFFICHAGES = {cas: reference["affichage"] for cas, reference in _lire("affichage").items()}
PREFERENCES = _lire("preferences")
ENVELOPPE = json.loads((CONTRAT / "atelier.json").read_text(encoding="utf-8"))
SORTIE = ENVELOPPE["sortie"]


def atelier(*cas: str) -> dict[str, Any]:
    """Réponse de la commande `atelier` : l'enveloppe de référence, une pièce par cas d'affichage,
    nommée comme lui, sur le modèle de la première pièce de l'enveloppe."""
    modele = ENVELOPPE["pieces"][0]
    return {
        **ENVELOPPE,
        "pieces": [{**modele, "nom": nom, "affichage": AFFICHAGES[nom]} for nom in cas],
    }


def reponses_par_defaut() -> dict[str, Any]:
    """Une réponse par commande Tauri ; `None` est le `Ok(())` d'une commande qui ne rend rien."""
    return {
        "atelier": atelier("ok", "en_cours", "echec"),
        "preferences": PREFERENCES["fichier_absent"],
        "generer": None,
        "arreter": None,
        "noter_preferences": None,
    }


@dataclass
class Ecran:
    """La page du banc, les requêtes distantes arrêtées et les erreurs de la page ; un test qui en
    provoque exprès les vide avant son démontage."""

    page: Page
    serveur: str
    distantes: list[str] = field(default_factory=list)
    erreurs: list[str] = field(default_factory=list)

    def relever(self) -> None:
        """Échoue s'il y a eu une requête distante ou une erreur de page ; appelé au démontage."""
        if self.distantes:
            pytest.fail(f"requêtes vers une origine distante : {self.distantes}")
        if self.erreurs:
            pytest.fail(f"erreurs de la page : {self.erreurs}")

    def ouvrir(self, reponses: dict[str, Any] | None = None) -> Response | None:
        """Charge `index.html` avec le bouchon, qui rend `reponses` telles quelles."""
        bouchon = {"reponses": reponses_par_defaut() if reponses is None else reponses}
        self.page.add_init_script(
            script=f"window.__BOUCHON__ = {json.dumps(bouchon)};\n"
            + BOUCHON.read_text(encoding="utf-8")
            + GEL
        )
        return self.page.goto(f"{self.serveur}/index.html")

