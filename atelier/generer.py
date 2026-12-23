"""`uv run generer <nom>` : contrôle une pièce (`piece.py` build123d ou `scene.py` Blender), la
rend en PNG, l'exporte. Sans nom : menu de sélection. Contrat avec l'IDE : `docs/generer.md`.
"""

import fcntl
import hashlib
import importlib.util
import json
import math
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import termios
import threading
import traceback
from datetime import datetime
from pathlib import Path

import questionary
from build123d import Part, Shape, export_step, export_stl
from prompt_toolkit.keys import Keys
from questionary.prompts.common import InquirerControl

from atelier import blender, imprimabilite
from atelier.controles import AVERTISSEMENT, ECHEC, controler, controler_maillage
from atelier.dependances import relever
from atelier.rendu import VUES, composer, rendre

RACINE = Path(__file__).resolve().parents[1]
NOM = re.compile(r"[a-z][a-z0-9_]{0,63}")
ID_PIECE = re.compile(r"[a-z][a-z0-9_]{0,63}(/[a-z][a-z0-9_]{0,63})?")
USAGE, ECHEC_PIECE, ANNULE = 2, 1, 130
FICHIERS = ("piece.py", "scene.py")  # build123d, Blender
# Dossiers du dépôt dont une pièce peut dépendre ; `atelier/` et `.venv/` restent hors du relevé.
DOSSIERS_DEPENDANCES = ("pieces", "commun")
_LANCEUR_SOUS_PIECE = (
    "import sys; from pathlib import Path; from atelier.generer import main; "
    "sys.exit(main([sys.argv[1]], racine=Path(sys.argv[2]), sortie=Path(sys.argv[3])))"
)

# Forme de `out/<nom>.json` : la changer, c'est relever ce numéro (.agents/rules/contrat.md).
VERSION_ETAT = 1
EN_COURS, OK, INTERROMPU, ERREUR_USAGE = "en cours", "OK", "interrompu", "erreur d'usage"
ETAT_FINAL = {ECHEC_PIECE: ECHEC, USAGE: ERREUR_USAGE, ANNULE: INTERROMPU}


def id_valide(identifiant: str) -> bool:
    """Valide `<nom>` ou `<lot>/<piece>`, chaque segment sur `[a-z][a-z0-9_]{0,63}`."""
    return bool(ID_PIECE.fullmatch(identifiant))


def _sources(dossier: Path) -> list[Path]:
    return [dossier / f for f in FICHIERS if (dossier / f).is_file()]


def _sous_pieces_brutes(dossier: Path) -> list[str]:
    if not dossier.is_dir():
        return []
    try:
        entrees = list(dossier.iterdir())
    except OSError:
        return []
    return sorted(
        sous.name
        for sous in entrees
        if sous.is_dir() and any((sous / f).is_file() for f in FICHIERS)
    )


def _est_hybride(dossier: Path) -> bool:
    return dossier.is_dir() and bool(_sources(dossier)) and bool(_sous_pieces_brutes(dossier))


def _est_ebauche(dossier: Path) -> bool:
    return (
        dossier.is_dir()
        and not _sources(dossier)
        and not _sous_pieces_brutes(dossier)
        and (dossier / "NOTES.md").is_file()
    )


def _lots(disponibles: list[str]) -> dict[str, list[str]]:
    lots: dict[str, list[str]] = {}
    for identifiant in disponibles:
        if "/" in identifiant:
            lot = identifiant.split("/", 1)[0]
            lots.setdefault(lot, []).append(identifiant)
    return lots


def inventaire(racine: Path) -> tuple[list[str], list[str]]:
    """Identifiants canoniques générables (`<nom>` ou `<lot>/<piece>`) et dossiers écartés."""
    pieces = racine / "pieces"
    if not pieces.is_dir():
        return [], []
    try:
        dossiers = sorted(pieces.iterdir())
    except OSError:
        return [], []
    disponibles: list[str] = []
    ecartes: list[str] = []
    for dossier in dossiers:
        if not dossier.is_dir():
            continue
        racine_sources = _sources(dossier)
        enfants = _sous_pieces_brutes(dossier)
        if not racine_sources and not enfants:
            continue
        if not NOM.fullmatch(dossier.name):
            ecartes.append(dossier.name)
            continue
        if racine_sources and enfants:
            continue  # dossier hybride : refusé explicitement à l'appel
        if racine_sources:
            disponibles.append(dossier.name)
        else:
            for sous in enfants:
                identifiant = f"{dossier.name}/{sous}"
                if NOM.fullmatch(sous):
                    disponibles.append(identifiant)
                else:
                    ecartes.append(identifiant)
    return sorted(disponibles), sorted(ecartes)


def _interactif() -> bool:
    return all(flux is not None and flux.isatty() for flux in (sys.stdin, sys.stdout))


def _vider_la_frappe() -> None:
    """Jette les touches tapées avant l'affichage du menu : un Entrée en avance validerait à l'aveugle."""
    try:
        termios.tcflush(sys.stdin.fileno(), termios.TCIFLUSH)
    except (termios.error, OSError, ValueError, AttributeError):
        pass  # pas de terminal derrière l'entrée standard : rien à jeter


COLLAGE = object()
DELAI_ECHAP = 0.1  # secondes


def _preparer(disponibles: list[str]):
    """Le menu de questionary, corrigé : sous un filtre sans résultat, avec une lettre accentuée
    ou un collage, Entrée ne valide aucune pièce."""
    question = questionary.select("Pièce à générer", choices=disponibles, use_search_filter=True, use_jk_keys=False)
    menu = next(c for c in question.application.layout.find_all_controls() if isinstance(c, InquirerControl))
    touches = question.application.key_bindings
    dessiner = menu.text

    def sans_resultat() -> bool:
        menu.filtered_choices  # recalcule found_in_search pour le filtre courant
        return bool(menu.search_filter) and not menu.found_in_search

    def liste():
        return [("class:search_none", "   aucune pièce ne correspond")] if sans_resultat() else dessiner()

    menu.text = liste

    @touches.add(Keys.Any)
    def _(evenement):
        # questionary ne filtre que sur l'ASCII : le reste entre aussi dans le filtre, où il se voit.
        if not evenement.data.isascii():
            menu.add_search_character(evenement.data)

    @touches.add(Keys.ControlM, eager=True)
    def _(evenement):
        if not sans_resultat():
            menu.is_answered = True
            evenement.app.exit(result=menu.get_pointed_at().value)

    @touches.add(Keys.BracketedPaste)
    def _(evenement):
        evenement.app.exit(result=COLLAGE)

    # Pas de `eager` : Échap ouvre aussi la séquence des flèches. Le délai court évite d'attendre
    # une seconde la suite d'une combinaison avant de quitter.
    @touches.add(Keys.Escape)
    def _(evenement):
        evenement.app.exit(exception=KeyboardInterrupt, style="class:aborting")

    question.application.timeoutlen = DELAI_ECHAP
    question.application.ttimeoutlen = DELAI_ECHAP

    return question, menu


def _choisir(disponibles: list[str]) -> str | None:
    """Menu aux flèches, filtré à la frappe. `None` si rien n'est choisi."""
    question, _ = _preparer(disponibles)
    _vider_la_frappe()
    choix = question.ask(kbi_msg="Annulé.")
    if choix is COLLAGE:
        print("generer : le menu n'accepte pas le collage : taper le nom, ou le passer en argument", file=sys.stderr)
        return None
    if choix == "":  # Échap puis Entrée : prompt_toolkit rend une chaîne vide
        print("Annulé.")
        return None
    return choix


def _erreur(message: str, etat: dict | None = None) -> int:
    print(f"generer : {message}", file=sys.stderr)
    if etat is not None:
        etat["message"] = message
    return USAGE


def _echec(etat: dict, message: str) -> int:
    print(f"generer : {ECHEC} — {message}", file=sys.stderr)
    etat["message"] = message
    return ECHEC_PIECE


def _charger(nom: str, chemin: Path):
    spec = importlib.util.spec_from_file_location(f"piece_{nom.replace('/', '__')}", chemin)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return getattr(module, "construire", None)


def _dossiers_releves(racine: Path) -> list[str]:
    """Chemins absolus des dossiers dont les modules importés comptent comme dépendances."""
    return [str(racine.resolve() / dossier) for dossier in DOSSIERS_DEPENDANCES]


def _noter_dependances(etat: dict, racine: Path, chemin: Path, charges: dict[str, str]) -> None:
    """Ajoute aux empreintes celles des fichiers chargés sous `pieces/` et `commun/`, hors la source,
    prises à l'import (`atelier/dependances.py`)."""
    racine, source = racine.resolve(), chemin.resolve()
    dependances = {}
    for fichier, somme in charges.items():
        fichier = Path(fichier).resolve()
        if fichier != source and fichier.is_relative_to(racine):
            relatif = fichier.relative_to(racine)
            if relatif.parts[0] in DOSSIERS_DEPENDANCES:
                dependances[relatif.as_posix()] = somme
    etat["empreintes"].update(sorted(dependances.items()))


def _choix_du_menu(disponibles: list[str]) -> list:
    """Pièces seules, et pour chaque lot l'entrée `<lot> (tout le lot)` puis ses sous-pièces."""
    lots = _lots(disponibles)
    if not lots:
        return disponibles
    entrees: list = []
    lots_vus: set[str] = set()
    for identifiant in disponibles:
        if "/" in identifiant:
            lot = identifiant.split("/", 1)[0]
            if lot not in lots_vus:
                lots_vus.add(lot)
                entrees.append(questionary.Choice(f"{lot} (tout le lot)", value=lot))
        entrees.append(identifiant)
    return entrees


def _generer_lot(lot: str, pieces: list[str], racine: Path, base: Path) -> int:
    """Génère les sous-pièces du lot en sous-processus isolés dans le même groupe de processus."""
    racine_abs = racine.resolve()
    base_abs = base.resolve()
    precedents = _intercepter_les_signaux()
    premier_echec = 0
    reussies = 0
    echecs: list[str] = []
    enfant: subprocess.Popen | None = None
    try:
        for identifiant in pieces:
            enfant = subprocess.Popen(
                [sys.executable, "-c", _LANCEUR_SOUS_PIECE, identifiant, str(racine_abs), str(base_abs)],
                cwd=racine_abs,
            )
            code = enfant.wait()
            enfant = None
            if code in (ANNULE, -signal.SIGINT, -signal.SIGTERM):
                return ANNULE
            if code == 0:
                reussies += 1
            elif code < 0:
                echecs.append(f"{identifiant} (signal {-code})")
                if premier_echec == 0:
                    premier_echec = ECHEC_PIECE
            else:
                echecs.append(f"{identifiant} (code {code})")
                if premier_echec == 0:
                    premier_echec = code
    except KeyboardInterrupt:
        if enfant is not None and enfant.poll() is None:
            try:
                enfant.terminate()
            except OSError:
                pass
            enfant.wait()
        return ANNULE
    finally:
        _restaurer_les_signaux(precedents)
    resume = f"lot {lot} : {reussies}/{len(pieces)} OK"
    if echecs:
        resume += f" — échecs : {', '.join(echecs)}"
    print(resume)
    return premier_echec


def main(argv: list[str] | None = None, racine: Path = RACINE, sortie: Path | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    disponibles, ecartes = inventaire(racine)
    for nom in ecartes:
        print(f"generer : pieces/{nom!r} ignoré (nom attendu : minuscules, chiffres, _)", file=sys.stderr)
    if len(args) > 1:
        return _erreur("une seule pièce à la fois — usage : uv run generer <nom>")
    if args:
        cible = args[0]
    elif disponibles and _interactif():
        cible = _choisir(_choix_du_menu(disponibles))
        if cible is None:
            return ANNULE
    else:
        # Hors terminal (script, tuyau), un menu attendrait une saisie qui ne viendra pas.
        print("Pièces disponibles :", ", ".join(disponibles) or "aucune")
        return 0
    if not id_valide(cible):
        return _erreur(f"nom de pièce invalide « {cible} » (attendu : minuscules, chiffres, _)")

    base = sortie or racine / "out"
    if "/" in cible:
        lot, _feuille = cible.split("/", 1)
        if _est_hybride(racine / "pieces" / lot):
            return _erreur(
                f"pieces/{lot} est hybride : garder soit piece.py/scene.py à la racine, "
                "soit des sous-dossiers pièces, pas les deux"
            )
        sources = _sources(racine / "pieces" / cible)
        if not sources:
            return _erreur(f"pièce inconnue « {cible} » — disponibles : {', '.join(disponibles) or 'aucune'}")
        if len(sources) > 1:
            return _erreur(f"pieces/{cible} a piece.py et scene.py : une pièce = une filière, en garder un")
        chemin = sources[0]
    else:
        dossier = racine / "pieces" / cible
        if _est_hybride(dossier):
            return _erreur(
                f"pieces/{cible} est hybride : garder soit piece.py/scene.py à la racine, "
                "soit des sous-dossiers pièces, pas les deux"
            )
        if _est_ebauche(dossier):
            return _erreur(f"pieces/{cible} est une ébauche sans source (piece.py ou scene.py)")
        lots = _lots(disponibles)
        if cible in lots:
            return _generer_lot(cible, lots[cible], racine, base)
        sources = _sources(dossier)
        if not sources:
            return _erreur(f"pièce inconnue « {cible} » — disponibles : {', '.join(disponibles) or 'aucune'}")
        if len(sources) > 1:
            return _erreur(f"pieces/{cible} a piece.py et scene.py : une pièce = une filière, en garder un")
        chemin = sources[0]

    precedents = _intercepter_les_signaux()
    try:
        return _sous_verrou(cible, chemin, racine, base)
    except KeyboardInterrupt:  # Ctrl+C ou SIGTERM, y compris pendant l'attente du verrou
        return ANNULE
    finally:
        _restaurer_les_signaux(precedents)


def _arreter(_signal, _cadre) -> None:
    """Premier SIGTERM ou SIGINT : le run s'interrompt comme sur Ctrl+C, les suivants sont ignorés."""
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    signal.signal(signal.SIGINT, signal.SIG_IGN)
    raise KeyboardInterrupt


def _intercepter_les_signaux() -> dict:
    """SIGTERM suit le chemin de Ctrl+C, un seul signal servant : `uv run` relaie le signal de son
    groupe. Fil principal seulement, `main()` tournant aussi dans pytest."""
    if threading.current_thread() is not threading.main_thread():
        return {}
    precedents = {s: signal.getsignal(s) for s in (signal.SIGTERM, signal.SIGINT)}
    precedents = {s: avant for s, avant in precedents.items() if avant is not signal.SIG_IGN}
    for s in precedents:
        signal.signal(s, _arreter)
    return precedents


def _restaurer_les_signaux(precedents: dict) -> None:
    """Remet les gestionnaires d'avant. Après un signal, ils restent ignorés jusqu'à la sortie :
    le relais de `uv run` peut arriver une fois le run conclu."""
    for s, avant in precedents.items():
        if signal.getsignal(s) is _arreter:
            signal.signal(s, avant)


def _sous_verrou(nom: str, chemin: Path, racine: Path, base: Path) -> int:
    """Un run à la fois par pièce : le verrou `base/<nom>.lock` se relâche à la fermeture."""
    verrou_chemin = base / f"{nom}.lock"
    verrou_chemin.parent.mkdir(parents=True, exist_ok=True)
    with open(verrou_chemin, "a") as verrou:  # en écriture : sa fermeture se voit (inotify)
        try:
            fcntl.flock(verrou, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print(f"generer : {nom} est déjà en cours de génération, attente…", file=sys.stderr, flush=True)
            fcntl.flock(verrou, fcntl.LOCK_EX)
        return _run(nom, chemin, racine, base)


class _Copie:
    """Flux de sortie recopié dans le `.log` du run. Un terminal fermé n'arrête pas le run : le
    `.log` garde tout."""

    def __init__(self, flux, log):
        self._flux, self._log = flux, log

    def write(self, texte: str) -> int:
        try:
            self._log.write(texte)
        except OSError:  # disque plein : le run continue, son état final reste écrit
            pass
        try:
            try:
                self._flux.write(texte)
            except UnicodeEncodeError:  # flux strict (stdout) : ce qu'il ne peut pas encoder s'y écrit échappé
                encodage = getattr(self._flux, "encoding", None) or "utf-8"
                self._flux.write(texte.encode(encodage, "backslashreplace").decode(encodage))
        except OSError:
            pass
        return len(texte)

    def writelines(self, lignes) -> None:
        for ligne in lignes:
            self.write(ligne)

    def flush(self) -> None:
        try:
            self._log.flush()
        except OSError:
            pass
        try:
            self._flux.flush()
        except OSError:
            pass

    def __getattr__(self, attribut):
        return getattr(self._flux, attribut)


def _mesure(valeur: float) -> float | None:
    """Une mesure pour l'état : arrondie au µm près, `null` si elle n'est pas finie (JSON n'a ni NaN
    ni Infinity)."""
    return round(valeur, 3) if math.isfinite(valeur) else None


def _maintenant() -> str:
    return datetime.now().astimezone().isoformat(timespec="seconds")


def _directions() -> dict:
    """Direction de la caméra et haut de l'image de chaque vue, en listes JSON."""
    return {vue: [list(direction), list(haut)] for vue, (direction, haut, _) in VUES.items()}


def _ecrire_etat(base: Path, nom: str, etat: dict) -> None:
    """Écrit `base/<nom>.json` d'un coup (fichier temporaire puis renommage) : un lecteur ne voit
    jamais un fichier à moitié écrit. Un texte hors UTF-8 y devient « ? »."""
    document = {**etat, "fichiers": [f.relative_to(base).as_posix() for f in etat["fichiers"]]}
    temporaire = base / f"{nom}.json.tmp"
    temporaire.parent.mkdir(parents=True, exist_ok=True)
    texte = json.dumps(document, ensure_ascii=False, indent=2, allow_nan=False) + "\n"
    temporaire.write_text(texte, encoding="utf-8", errors="replace")
    os.replace(temporaire, base / f"{nom}.json")


def _nom_etat(code: int, ecarts: list[dict]) -> str:
    if code == 0:
        return AVERTISSEMENT if any(e["niveau"] == AVERTISSEMENT for e in ecarts) else OK
    return ETAT_FINAL[code]


def _run(nom: str, chemin: Path, racine: Path, base: Path) -> int:
    """Le run sous verrou : état « en cours », sortie recopiée, puis état final sur tous les chemins."""
    etat = {
        "version": VERSION_ETAT,
        "etat": EN_COURS,
        "code": None,
        "debut": _maintenant(),
        "fin": None,
        "groupe": os.getpgid(0),
        "empreintes": {},
        "log": f"{nom}.log",
        "message": None,
        "ecarts": [],
        "dimensions": None,
        "volume": None,
        "fichiers": [],
        "vues": None,
    }
    # Un signal reçu avant `_generer` laisse ce code : l'état dit « interrompu ».
    code = ANNULE
    flux = sys.stdout, sys.stderr
    log = None
    try:
        try:
            # Ouvert après le verrou : un run en attente ne tronque pas le `.log` du run en cours.
            log = open(base / etat["log"], "w", encoding="utf-8", errors="backslashreplace", buffering=1)
            sys.stdout, sys.stderr = _Copie(flux[0], log), _Copie(flux[1], log)
            source = chemin.relative_to(racine).as_posix()
            etat["empreintes"] = {source: hashlib.sha256(chemin.read_bytes()).hexdigest()}
            _ecrire_etat(base, nom, etat)
            code = _generer(nom, chemin, racine, base / nom, etat)
        except KeyboardInterrupt:
            print("generer : interrompu", file=sys.stderr)
            etat["message"] = None
            code = ANNULE
        except BaseException as erreur:  # SystemExit compris : l'état dit toujours le vrai code
            traceback.print_exc()
            code = _echec(etat, f"erreur inattendue ({type(erreur).__name__} : {erreur})")
        finally:
            sys.stdout, sys.stderr = flux
            if log is not None:
                try:
                    log.close()
                except OSError:
                    pass
    finally:
        # Un signal reçu pendant cette écriture laisse « en cours » : verrou libre, lu « interrompu ».
        etat.update(etat=_nom_etat(code, etat["ecarts"]), code=code, fin=_maintenant(), vues=_directions())
        _ecrire_etat(base, nom, etat)
    return code


def _generer(nom: str, chemin: Path, racine: Path, dossier: Path, etat: dict) -> int:
    if chemin.name == "scene.py":
        try:
            executable = blender.executable()
        except blender.BlenderIntrouvable as erreur:
            return _erreur(str(erreur), etat)

    # Vidé d'abord : après un échec, aucun export d'un run précédent ne doit rester.
    if dossier.exists():
        shutil.rmtree(dossier)
    dossier.mkdir(parents=True)

    if chemin.name == "scene.py":
        return _generer_blender(nom, chemin, racine, executable, dossier, etat)
    return _generer_build123d(nom, chemin, racine, dossier, etat)


def _conclure(ecarts, ecrits: list[Path], exporter, etat: dict) -> int:
    """Affiche les écarts ; exporte si aucun n'est un ÉCHEC. Commun aux deux filières."""
    etat["ecarts"] = [{"niveau": e.niveau, "message": e.message} for e in ecarts]
    echec = any(e.niveau == ECHEC for e in ecarts)
    for ecart in ecarts:
        print(f"  {ecart.niveau} : {ecart.message}")
    if not echec:
        ecrits += exporter()
    for fichier in ecrits:
        print(f"  écrit : {fichier}")
    if echec:
        return _echec(etat, "rien n'est exporté")
    return 0


def _imprimabilite(mesures: dict) -> list:
    ligne, ecarts = imprimabilite.resumer(mesures)
    print(f"  {ligne}")
    return ecarts


def _generer_build123d(nom: str, chemin: Path, racine: Path, dossier: Path, etat: dict) -> int:
    charges = {}
    try:
        with relever(charges, _dossiers_releves(racine)):
            construire = _charger(nom, chemin)
            if not callable(construire):
                return _erreur(f"{chemin} doit exposer une fonction construire() qui rend un Part", etat)
            piece = construire()
    except (Exception, SystemExit):  # sys.exit() dans une pièce est une erreur de la pièce
        traceback.print_exc()
        return _echec(etat, f"{chemin} a levé une exception")
    finally:
        _noter_dependances(etat, racine, chemin, charges)

    ecarts = controler(piece)
    ecrits = etat["fichiers"]
    if isinstance(piece, Shape):
        try:
            ecrits += rendre(piece, dossier)
        except Exception as erreur:
            print(f"generer : rendu impossible ({type(erreur).__name__} : {erreur})", file=sys.stderr)
        boite = piece.bounding_box()
        etat["dimensions"] = [_mesure(boite.size.X), _mesure(boite.size.Y), _mesure(boite.size.Z)]
        etat["volume"] = _mesure(piece.volume)
        print(f"{nom} : {boite.size.X:.2f} × {boite.size.Y:.2f} × {boite.size.Z:.2f} mm, {piece.volume / 1000:.2f} cm³")
    if isinstance(piece, Part) and piece.solids():
        try:
            ecarts += _imprimabilite(imprimabilite.mesurer(piece))
        except Exception as erreur:
            print(f"generer : imprimabilité non mesurée ({type(erreur).__name__} : {erreur})", file=sys.stderr)

    def exporter():
        feuille = nom.rsplit("/", 1)[-1]
        step, stl = dossier / f"{feuille}.step", dossier / f"{feuille}.stl"
        export_step(piece, step)
        export_stl(piece, stl)
        return [step, stl]

    return _conclure(ecarts, ecrits, exporter, etat)


def _generer_blender(nom: str, chemin: Path, racine: Path, executable: str, dossier: Path, etat: dict) -> int:
    with tempfile.TemporaryDirectory(prefix="generer-") as travail:
        travail = Path(travail)
        try:
            reponse = blender.executer(
                executable, chemin, _directions(), _dossiers_releves(racine), travail, racine=racine
            )
        except blender.BlenderEchoue as erreur:
            return _echec(etat, str(erreur))
        _noter_dependances(etat, racine, chemin, reponse.get("dependances", {}))
        if "erreur_usage" in reponse:
            return _erreur(reponse["erreur_usage"], etat)
        if "erreur" in reponse:
            print(reponse["erreur"], end="", file=sys.stderr)
            return _echec(etat, f"{chemin} a levé une exception")

        mesures = reponse["mesures"]
        ecarts = controler_maillage(mesures)
        ecrits = etat["fichiers"]
        if "erreur_imprimabilite" in reponse:
            print(f"generer : imprimabilité non mesurée ({reponse['erreur_imprimabilite']})", file=sys.stderr)
        if "erreur_rendu" in reponse:
            print(f"generer : rendu impossible ({reponse['erreur_rendu']})", file=sys.stderr)
        for vue, rendu in reponse.get("rendus", {}).items():
            try:
                ecrits.append(composer(vue, Path(rendu["fichier"]), rendu["cadrage"], rendu["emprise"],
                                       reponse["centre"], dossier / f"{vue}.png"))
            except Exception as erreur:
                print(f"generer : rendu impossible ({vue} : {type(erreur).__name__} : {erreur})", file=sys.stderr)
        if mesures.get("type") == "MESH" and mesures["faces"]:
            taille = [b - a for a, b in zip(mesures["boite_min"], mesures["boite_max"])]
            etat["dimensions"] = [_mesure(t) for t in taille]
            etat["volume"] = _mesure(mesures["volume"])
            print(f"{nom} : {taille[0]:.2f} × {taille[1]:.2f} × {taille[2]:.2f} mm, "
                  f"{mesures['volume'] / 1000:.2f} cm³ (maillage Blender)")
        if "imprimabilite" in mesures:
            ecarts += _imprimabilite(mesures["imprimabilite"])

        def exporter():
            feuille = nom.rsplit("/", 1)[-1]
            stl, blend = dossier / f"{feuille}.stl", dossier / f"{feuille}.blend"
            shutil.copyfile(travail / "piece.stl", stl)
            shutil.copyfile(travail / "piece.blend", blend)
            return [stl, blend]

        return _conclure(ecarts, ecrits, exporter, etat)


if __name__ == "__main__":
    sys.exit(main())
