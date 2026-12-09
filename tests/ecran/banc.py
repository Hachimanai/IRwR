"""Données et page du banc d'écran : sorties de référence de `tests/fixtures/contrat/`, réponses
du bouchon de `window.__TAURI__`, et la page servie."""

import io
import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import pytest
from PIL import Image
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


def _pixel() -> bytes:
    tampon = io.BytesIO()
    Image.new("RGB", (1, 1), "white").save(tampon, "PNG")
    return tampon.getvalue()


# Un PNG d'un pixel blanc et une trace de run, servis par défaut pour out/.
PIXEL = _pixel()
TRACE = "generer : trace du run\n".encode()


def atelier(
    *cas: str, bambu: bool = False, exports: dict[str, str] | None = None
) -> dict[str, Any]:
    """Réponse de la commande `atelier` : l'enveloppe de référence, une pièce par cas d'affichage,
    nommée comme lui, sur le modèle de la première pièce de l'enveloppe ; `exports` donne
    l'export des pièces que Bambu Studio peut ouvrir."""
    modele = ENVELOPPE["pieces"][0]
    exports = exports or {}
    return {
        **ENVELOPPE,
        "bambu": bambu,
        "pieces": [
            {**modele, "nom": nom, "affichage": AFFICHAGES[nom], "export": exports.get(nom)}
            for nom in cas
        ],
    }


def reponses_par_defaut() -> dict[str, Any]:
    """Une réponse par commande Tauri ; `None` est le `Ok(())` d'une commande qui ne rend rien."""
    return {
        "atelier": atelier("ok", "en_cours", "echec"),
        "preferences": PREFERENCES["fichier_absent"],
        "generer": None,
        "arreter": None,
        "noter_preferences": None,
        "ouvrir_bambu": None,
        "tracer_ecran": None,
    }


@dataclass
class Ecran:
    """La page du banc, les requêtes distantes arrêtées et les erreurs de la page ; un test qui en
    provoque exprès les vide avant son démontage."""

    page: Page
    serveur: str
    distantes: list[str] = field(default_factory=list)
    erreurs: list[str] = field(default_factory=list)
    # Fichiers de out/ servis par le protocole asset, par chemin relatif à `out/` ; à défaut,
    # un pixel pour un PNG et une trace pour un .log.
    sortie: dict[str, bytes] = field(default_factory=dict)

    def lire(self, relatif: str) -> bytes | None:
        """Le contenu servi pour `out/<relatif>`, `None` pour un 404."""
        if relatif in self.sortie:
            return self.sortie[relatif]
        if relatif.endswith(".png"):
            return PIXEL
        if relatif.endswith(".log"):
            return TRACE
        return None

    def relever(self) -> None:
        """Échoue s'il y a eu une requête distante ou une erreur de page ; appelé au démontage."""
        if self.distantes:
            pytest.fail(f"requêtes vers une origine distante : {self.distantes}")
        if self.erreurs:
            pytest.fail(f"erreurs de la page : {self.erreurs}")

    def ouvrir(
        self, reponses: dict[str, Any] | None = None, refus: dict[str, str] | None = None
    ) -> Response | None:
        """Charge `index.html` avec le bouchon, qui rend `reponses` telles quelles et rejette les
        commandes de `refus` avec leur message ; attend la fin du démarrage de l'écran."""
        bouchon = {
            "reponses": reponses_par_defaut() if reponses is None else reponses,
            "refus": refus or {},
        }
        self.page.add_init_script(
            script=f"window.__BOUCHON__ = {json.dumps(bouchon)};\n"
            + BOUCHON.read_text(encoding="utf-8")
            + GEL
        )
        reponse = self.page.goto(f"{self.serveur}/index.html")
        self.page.wait_for_selector("body[data-pret]", state="attached")
        return reponse

    def emettre(self, payload: Any) -> None:
        """Pousse l'événement `affichage`, comme le cœur."""
        self.page.evaluate("(p) => window.__BOUCHON__.emettre('affichage', p)", payload)

    def appels(self, commande: str) -> list[dict[str, Any]]:
        """Arguments des appels de `commande` faits par la page, dans l'ordre."""
        return [
            a["arguments"]
            for a in self.page.evaluate("window.__BOUCHON__.appels")
            if a["commande"] == commande
        ]

