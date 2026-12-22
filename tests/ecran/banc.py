"""Données et page du banc d'écran : sorties de référence de `tests/fixtures/contrat/`, réponses
du bouchon de `window.__TAURI__`, et la page servie."""

import io
import itertools
import json
import re
import struct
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
# demandes et réponses (`retour` ou `refus`) d'`ecrire_cote`, enveloppe de la réponse `atelier`.
AFFICHAGES = {cas: reference["affichage"] for cas, reference in _lire("affichage").items()}
PREFERENCES = _lire("preferences")
ECRITURES = _lire("ecrire_cote")
ENVELOPPE = json.loads((CONTRAT / "atelier.json").read_text(encoding="utf-8"))
# Champ `terminal` d'une ligne de pièce, par cas d'`affichage::terminal` (états de la zone).
TERMINAUX = {cas: reference["terminal"] for cas, reference in _lire("terminal").items()}
# Demandes de bandeau de fermeture (événement « fermeture ») pour 2, 1 et 0 terminaux vivants.
FERMETURES = json.loads((CONTRAT / "fermeture.json").read_text(encoding="utf-8"))
SORTIE = ENVELOPPE["sortie"]


def png(largeur: int, hauteur: int) -> bytes:
    """Un PNG blanc de `largeur` × `hauteur` px."""
    tampon = io.BytesIO()
    Image.new("RGB", (largeur, hauteur), "white").save(tampon, "PNG")
    return tampon.getvalue()


def pave(x: float, y: float, z: float, origine: tuple[float, float] = (0.0, 0.0)) -> bytes:
    """STL binaire d'un pavé de `x` × `y` × `z` mm posé sur Z = 0, son coin bas à `origine`."""
    ox, oy = origine
    coins = list(itertools.product((ox, ox + x), (oy, oy + y), (0.0, z)))
    # Deux triangles par face, dans l'ordre direct vu de l'extérieur.
    faces = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
    triangles = [t for a, b, c, d in faces for t in ((a, b, c), (a, c, d))]
    corps = b"".join(
        struct.pack("<3f", 0.0, 0.0, 0.0)
        + b"".join(struct.pack("<3f", *coins[i]) for i in triangle)
        + b"\0\0"
        for triangle in triangles
    )
    return bytes(80) + struct.pack("<I", len(triangles)) + corps


# Un PNG d'un pixel blanc, un pavé de 20 × 10 × 10 mm (les dimensions des états d'exemple) et
# une trace de run, servis par défaut pour out/.
PIXEL = png(1, 1)
PAVE = pave(20, 10, 10)
TRACE = "generer : trace du run\n".encode()


def atelier(
    *cas: str, bambu: bool = False, exports: dict[str, str] | None = None
) -> dict[str, Any]:
    """Réponse de `atelier` : l'enveloppe de référence, une pièce par cas d'affichage nommée comme
    lui ; `exports` : l'export de chaque pièce que Bambu Studio peut ouvrir."""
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


def piece(
    cas: str, nom: str | None = None, affichage: dict[str, Any] | None = None, **champs: Any
) -> dict[str, Any]:
    """Une pièce nommée `nom` (sinon `cas`), affichée comme le cas `cas` aux champs d'`affichage`
    près ; ses cotes : PAS = 14.0, TOTAL = 2 * PAS."""
    p = atelier(cas)["pieces"][0]
    return {**p, "nom": nom or cas, **champs, "affichage": {**p["affichage"], **(affichage or {})}}


def ouvrir(
    ecran: "Ecran",
    *pieces: str | dict[str, Any],
    choisie: str | None = None,
    depliees: bool = False,
    bambu: bool = False,
    exports: dict[str, str] | None = None,
) -> None:
    """Ouvre l'Établi sur `pieces` (cas de référence ou pièces bâties par `piece`), la pièce
    `choisie` (sinon la première) affichée ; `exports` : l'export des cas nommés."""
    faites = [
        p if isinstance(p, dict) else piece(p, export=(exports or {}).get(p)) for p in pieces
    ]
    reponses = reponses_par_defaut()
    reponses["atelier"] = {**atelier(bambu=bambu), "pieces": faites}
    reponses["preferences"] = {
        "derniere_piece": choisie or faites[0]["nom"],
        "vues_depliees": depliees,
    }
    ecran.ouvrir(reponses)


def emettre(ecran: "Ecran", *pieces: dict[str, Any], revision: int | None = None) -> None:
    """Pousse l'événement `affichage` de l'atelier fait de `pieces`."""
    ecran.emettre({**atelier(), "pieces": list(pieces)}, revision=revision)


def reponses_par_defaut() -> dict[str, Any]:
    """Une réponse par commande Tauri ; `None` est le `Ok(())` d'une commande qui ne rend rien."""
    return {
        "atelier": atelier("ok", "en_cours", "echec"),
        "creer_piece": atelier("ok", "en_cours", "echec"),
        "preferences": PREFERENCES["fichier_absent"],
        "generer": None,
        "arreter": None,
        "noter_preferences": None,
        "ouvrir_bambu": None,
        "tracer_ecran": None,
        "ecrire_cote": ECRITURES["ecrite"]["retour"],
        "terminal_ouvrir": None,
        "terminal_ecrire": None,
        "terminal_taille": None,
        "terminal_fermer": None,
        "terminal_lu": None,
        "quitter": None,
        "fermeture_montree": None,
    }


@dataclass
class Ecran:
    """La page du banc, les requêtes distantes arrêtées et les erreurs de la page ; un test qui en
    provoque exprès les vide avant son démontage."""

    page: Page
    serveur: str
    distantes: list[str] = field(default_factory=list)
    erreurs: list[str] = field(default_factory=list)
    # Fichiers de out/ servis au protocole asset (None : 404) ; à défaut, un
    # pixel pour un PNG, le pavé pour un STL, une trace pour un .log.
    sortie: dict[str, bytes | None] = field(default_factory=dict)
    _revision: int = 0

    def lire(self, relatif: str) -> bytes | None:
        """Le contenu servi pour `out/<relatif>`, `None` pour un 404."""
        if relatif in self.sortie:
            return self.sortie[relatif]
        if relatif.endswith(".png"):
            return PIXEL
        if relatif.endswith(".stl"):
            return PAVE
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
        self._revision = max(
            (
                r.get("revision", 0)
                for cle in ("atelier", "creer_piece")
                if isinstance((r := bouchon["reponses"].get(cle)), dict)
            ),
            default=0,
        )
        self.page.add_init_script(
            script=f"window.__BOUCHON__ = {json.dumps(bouchon)};\n"
            + BOUCHON.read_text(encoding="utf-8")
            + GEL
        )
        reponse = self.page.goto(f"{self.serveur}/index.html")
        self.page.wait_for_selector("body[data-pret]", state="attached")
        return reponse

    def repondre(self, commande: str, reponse: dict[str, Any]) -> None:
        """Fait rendre à `commande` le `retour` ou le `refus` de `reponse` à partir de maintenant."""
        retour = reponse.get("retour")
        if commande in ("atelier", "creer_piece") and isinstance(retour, dict):
            self._revision = max(self._revision, retour.get("revision", 0))
        self.page.evaluate(
            """([commande, reponse]) => {
          const bouchon = window.__BOUCHON__;
          bouchon.refus ??= {};
          delete bouchon.refus[commande];
          if ("refus" in reponse) bouchon.refus[commande] = reponse.refus;
          else bouchon.reponses[commande] = reponse.retour;
        }""",
            [commande, reponse],
        )

    def retenir(self, commande: str) -> None:
        """Garde les réponses de `commande` jusqu'à `relacher` : la demande reste « en vol »."""
        self.page.evaluate("(c) => { window.__BOUCHON__.retenir = [c]; }", commande)

    def relacher(self) -> None:
        """Rend la plus ancienne réponse retenue, telle que préparée à cet instant."""
        self.page.evaluate("window.__BOUCHON__.relacher()")

    def sortir(self, nom: str, texte: str, rang: int = -1) -> None:
        """Envoie `texte` au canal `rang` (le dernier par défaut) du faux terminal de `nom` ; un
        texte vide est le lot de fin."""
        self.page.evaluate("([n, t, r]) => window.__BOUCHON__.sortir(n, t, r)", [nom, texte, rang])

    def ecrit(self, nom: str) -> str:
        """Le texte du tampon de l'xterm de `nom` (lignes jointes, espaces de fin ôtés), "" sans
        xterm : le rendu WebGL n'en met aucun dans le DOM."""
        return self.page.evaluate(
            """(nom) => {
          const xterm = document.querySelector(`.ecran-terminal[data-nom="${nom}"]`)?.xterm;
          if (!xterm) return "";
          const tampon = xterm.buffer.active;
          const lignes = [];
          for (let i = 0; i < tampon.length; i++) {
            lignes.push(tampon.getLine(i).translateToString(true));
          }
          return lignes.join("\\n").trimEnd();
        }""",
            nom,
        )

    def emettre(self, payload: Any, *, revision: int | None = None) -> None:
        """Pousse l'événement `affichage`, comme le cœur."""
        if isinstance(payload, dict):
            if revision is None:
                self._revision += 1
                payload = {**payload, "revision": self._revision}
            else:
                self._revision = max(self._revision, revision)
                payload = {**payload, "revision": revision}
        self.page.evaluate("(p) => window.__BOUCHON__.emettre('affichage', p)", payload)

    def appels(self, commande: str) -> list[dict[str, Any]]:
        """Arguments des appels de `commande` faits par la page, dans l'ordre."""
        return [
            a["arguments"]
            for a in self.page.evaluate("window.__BOUCHON__.appels")
            if a["commande"] == commande
        ]


def ligne(ecran: Ecran) -> str:
    """Le texte vu de la ligne d'état, sans ce que seul le lecteur d'écran lit."""
    vu = ecran.page.locator("#ligne-etat").evaluate(
        """(el) => {
      const copie = el.cloneNode(true);
      copie.querySelectorAll(".lecteur").forEach((n) => n.remove());
      return copie.textContent;
    }"""
    )
    return re.sub(r"\s+", " ", vu).strip()
