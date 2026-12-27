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
PIECES_DIR = ENVELOPPE["pieces_dir"]


def schema(racine: str, nom: str = "schema_cotes.png", jeton: str = "v1") -> dict[str, str]:
    """Une entrée de schéma, dans la forme renvoyée par `inventaire::schemas_de`."""
    return {"nom": nom, "chemin": f"{racine}/schemas/{nom}", "jeton": jeton}


def png(largeur: int, hauteur: int) -> bytes:
    """Un PNG blanc de `largeur` × `hauteur` px."""
    tampon = io.BytesIO()
    Image.new("RGB", (largeur, hauteur), "white").save(tampon, "PNG")
    return tampon.getvalue()


def pave(
    x: float,
    y: float,
    z: float,
    origine: tuple[float, float] | tuple[float, float, float] = (0.0, 0.0),
) -> bytes:
    """STL binaire d'un pavé de `x` × `y` × `z` mm, son coin bas à `origine` (z = 0 par défaut)."""
    ox, oy = origine[0], origine[1]
    oz = origine[2] if len(origine) == 3 else 0.0
    coins = list(itertools.product((ox, ox + x), (oy, oy + y), (oz, oz + z)))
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
    exports = exports or {}
    return {
        **ENVELOPPE,
        "bambu": bambu,
        "pieces": [
            piece(nom, export=exports.get(nom), bambu=bambu)
            for nom in cas
        ],
    }


def piece(
    cas: str,
    nom: str | None = None,
    affichage: dict[str, Any] | None = None,
    *,
    bambu: bool | None = None,
    **champs: Any,
) -> dict[str, Any]:
    """Une pièce nommée `nom` (sinon `cas`), affichée comme le cas `cas` aux champs d'`affichage`
    près ; ses cotes : PAS = 14.0, TOTAL = 2 * PAS."""
    modele = ENVELOPPE["pieces"][0]
    identifiant = nom or cas
    export = champs.pop("export", None)
    exports = champs.pop("exports", [export] if export else [])
    raison_defaut = (
        "Bambu Studio introuvable"
        if bambu is False
        else (None if exports else "pas d'export")
    )
    raison_bambu = champs.pop("raison_bambu", raison_defaut)
    libelle = champs.pop("libelle", identifiant.rsplit("/", 1)[-1])
    cle_terminal = champs.pop("cle_terminal", identifiant.split("/", 1)[0])
    return {
        **modele,
        "nom": identifiant,
        "libelle": libelle,
        "genre": "piece",
        "cle_terminal": cle_terminal,
        "export": export,
        "exports": exports,
        "raison_bambu": raison_bambu,
        "pieces": [],
        **champs,
        "affichage": {**AFFICHAGES[cas], **(affichage or {})},
    }


def ebauche(
    nom: str,
    terminal: dict[str, Any] | None = None,
    *,
    bambu: bool | None = None,
    **champs: Any,
) -> dict[str, Any]:
    """Une ébauche (`NOTES.md` seul, sans source)."""
    return {
        **piece("jamais", nom, filiere=None, cotes=None),
        "genre": "ebauche",
        "raison_bambu": "Bambu Studio introuvable" if bambu is False else "ébauche sans export",
        "terminal": terminal or TERMINAUX["aucun"],
        "affichage": {
            **AFFICHAGES["jamais"],
            "detail": "ébauche",
            "generer": False,
        },
        **champs,
    }


def hybride(
    nom: str,
    terminal: dict[str, Any] | None = None,
    *,
    bambu: bool | None = None,
    **champs: Any,
) -> dict[str, Any]:
    """Un dossier hybride portant source racine et sous-dossiers pièces."""
    message = (
        "dossier hybride : garder soit piece.py/scene.py à la racine, "
        "soit des sous-dossiers pièces, pas les deux"
    )
    return {
        **piece("jamais", nom, filiere=None, cotes=None),
        "genre": "hybride",
        "raison_bambu": "Bambu Studio introuvable" if bambu is False else "dossier hybride",
        "terminal": terminal or TERMINAUX["aucun"],
        "affichage": {
            **AFFICHAGES["jamais"],
            "etat": "erreur d'usage",
            "symbole": "✗",
            "mot": "erreur d'usage",
            "detail": "dossier hybride",
            "message": message,
            "generer": False,
            "trace_ouverte": False,
        },
        **champs,
    }


_PRIORITE_LOT = {
    "en cours": 0,
    "en attente": 1,
    "ÉCHEC": 2,
    "erreur d'usage": 3,
    "illisible": 4,
    "interrompu": 5,
    "périmé": 6,
    "jamais": 7,
    "AVERTISSEMENT": 8,
    "OK": 9,
}

_SYMB_MOT = {
    "jamais": ("○", "jamais généré"),
    "en cours": ("↻", "en cours"),
    "en attente": ("…", "en attente"),
    "OK": ("✓", "OK"),
    "AVERTISSEMENT": ("!", "AVERTISSEMENT"),
    "ÉCHEC": ("✗", "ÉCHEC"),
    "erreur d'usage": ("✗", "erreur d'usage"),
    "interrompu": ("■", "interrompu"),
    "périmé": ("△", "périmé"),
    "illisible": ("?", "état illisible"),
}

_BANDEAUX = {
    "en cours": {"texte": "en cours", "meme_vide": True},
    "dernier réussi": {"texte": "dernier rendu réussi, pas la version actuelle", "meme_vide": False},
    "périmé": {"texte": "périmé", "meme_vide": False},
}


def _resume_lot(etats: list[str]) -> str | None:
    """Résumé court d'un lot, aligné sur `affichage::resume_lot`."""
    if not etats:
        return None
    total = len(etats)
    ok = sum(e == "OK" for e in etats)
    avert = sum(e == "AVERTISSEMENT" for e in etats)
    echec = sum(e in ("ÉCHEC", "erreur d'usage", "illisible") for e in etats)
    perime = sum(e == "périmé" for e in etats)
    jamais = sum(e == "jamais" for e in etats)
    cours = sum(e == "en cours" for e in etats)
    attente = sum(e == "en attente" for e in etats)
    interrompu = sum(e == "interrompu" for e in etats)
    if jamais == total:
        return f"0/{total} générées"
    if ok == total:
        return f"{total} OK"
    morceaux: list[str] = []
    if cours:
        morceaux.append(f"{cours} en cours")
    if attente:
        morceaux.append(f"{attente} en attente")
    if echec:
        morceaux.append(f"{echec} {'échec' if echec == 1 else 'échecs'}")
    if ok:
        morceaux.append(f"{ok} OK")
    if avert:
        morceaux.append(f"{avert} {'avertissement' if avert == 1 else 'avertissements'}")
    if perime:
        morceaux.append(f"{perime} {'périmée' if perime == 1 else 'périmées'}")
    if interrompu:
        morceaux.append(f"{interrompu} {'interrompue' if interrompu == 1 else 'interrompues'}")
    if jamais:
        morceaux.append(f"{total - jamais}/{total} générées")
    return " · ".join(morceaux) if morceaux else None


def lot(
    nom: str,
    sous_pieces: list[dict[str, Any]],
    *,
    affichage: dict[str, Any] | None = None,
    terminal: dict[str, Any] | None = None,
    bambu: bool | None = None,
    **champs: Any,
) -> dict[str, Any]:
    """Un lot et ses sous-pièces, dans la forme renvoyée par `commandes::photographier`."""
    zone = terminal or TERMINAUX["aucun"]
    enfants = [
        {
            **s,
            "cle_terminal": nom,
            "terminal": zone,
            **(
                {"raison_bambu": "Bambu Studio introuvable"}
                if bambu is False
                else {}
            ),
        }
        for s in sous_pieces
    ]
    etats = [s["affichage"]["etat"] for s in enfants]
    etat = min(etats, key=lambda e: _PRIORITE_LOT[e]) if etats else "jamais"
    symbole, mot = _SYMB_MOT[etat]
    marques = [s["affichage"]["vue_3d"] for s in enfants]
    if etat in ("en cours", "en attente"):
        vue_3d = "en cours"
    elif all(m == "vide" for m in marques):
        vue_3d = "vide"
    elif any(m == "dernier réussi" for m in marques):
        vue_3d = "dernier réussi"
    elif any(m == "périmé" for m in marques):
        vue_3d = "périmé"
    else:
        vue_3d = "nette"
    vues = next((s["affichage"]["vues"] for s in enfants if s["affichage"].get("vues")), None)
    relancer = etat in ("en cours", "en attente")
    arreter = any(
        s["affichage"]["arreter"] or s["affichage"]["etat"] == "en attente"
        for s in enfants
    )
    externe = any(s["affichage"].get("externe") for s in enfants)
    chronos = [s["affichage"]["chrono"] for s in enfants if s["affichage"].get("chrono")]
    ages = [s["affichage"]["age"] for s in enfants if s["affichage"].get("age")]
    presents = [s["export"] for s in enfants if s.get("export")]
    total = len(enfants)
    exports = presents if total > 0 and len(presents) == total else []
    if bambu is False:
        raison = "Bambu Studio introuvable"
    elif len(presents) < total or total == 0:
        manquantes = total - len(presents)
        raison = f"{manquantes}/{total} {'pièce' if manquantes == 1 else 'pièces'} sans export"
    else:
        raison = None
    aff_lot = {
        **AFFICHAGES["jamais"],
        "etat": etat,
        "symbole": symbole,
        "mot": mot,
        "detail": _resume_lot(etats),
        "externe": externe,
        "arreter": arreter,
        "chrono": min(chronos) if chronos else None,
        "age": None if relancer else (max(ages) if ages else None),
        "relancer": relancer,
        "generer": total > 0,
        "vue_3d": vue_3d,
        "vues_png": "vide",
        "bandeau_3d": _BANDEAUX.get(vue_3d),
        "bandeau_png": None,
        "vues": vues,
        "trace_ouverte": False,
        **(affichage or {}),
    }
    return {
        **piece("jamais", nom, filiere=None, cotes=None),
        "genre": "lot",
        "cle_terminal": nom,
        "export": None,
        "exports": exports,
        "raison_bambu": raison,
        "lancement": next((s["lancement"] for s in enfants if s.get("lancement")), None),
        "pieces": enfants,
        "terminal": zone,
        "affichage": aff_lot,
        **champs,
    }


def ouvrir(
    ecran: "Ecran",
    *pieces: str | dict[str, Any],
    choisie: str | None = None,
    depliees: bool = False,
    lots_deplies: list[str] | None = None,
    mode_lot_3d: str = "plateau",
    bambu: bool = False,
    exports: dict[str, str] | None = None,
) -> None:
    """Ouvre l'Établi sur `pieces` (cas de référence ou pièces bâties par `piece`), la pièce
    `choisie` (sinon la première) affichée ; `exports` : l'export des cas nommés."""
    faites = [
        p if isinstance(p, dict) else piece(p, export=(exports or {}).get(p), bambu=bambu)
        for p in pieces
    ]
    reponses = reponses_par_defaut()
    reponses["atelier"] = {**atelier(bambu=bambu), "pieces": faites}
    reponses["preferences"] = {
        "derniere_piece": choisie or faites[0]["nom"],
        "vues_depliees": depliees,
        "lots_deplies": lots_deplies or [],
        "mode_lot_3d": mode_lot_3d,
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
    # Fichiers de pieces/<racine>/schemas/ servis au protocole asset (None : 404).
    schemas: dict[str, bytes | None] = field(default_factory=dict)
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

    def lire_schema(self, relatif: str) -> bytes | None:
        """Le contenu servi pour `pieces/<relatif>` (sous `schemas/`), `None` pour un 404."""
        if relatif in self.schemas:
            return self.schemas[relatif]
        if "/schemas/" in relatif and relatif.lower().endswith(
            (".png", ".jpg", ".jpeg", ".webp", ".svg")
        ):
            return PIXEL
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
