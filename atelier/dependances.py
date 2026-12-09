"""Relevé des fichiers qu'une pièce importe pendant son chargement et `construire()`.

Bibliothèque standard seule : importé par `atelier/generer.py` et, dans Blender, par
`atelier/blender_scene.py`. `generer` donne les dossiers à relever et en retire la source.
"""

import builtins
import hashlib
import importlib.machinery
import importlib.util
import os
import sys
import threading
from collections.abc import Sequence
from contextlib import contextmanager


def _origine(nom: str, echoue: bool) -> str | None:
    """Fichier du module `nom` : celui chargé ou, après un import échoué, celui qu'il a tenté, sans
    rien exécuter."""
    module = sys.modules.get(nom)
    if module is not None:
        return getattr(module, "__file__", None)
    parent = nom.rpartition(".")[0]
    if not echoue or (parent and parent not in sys.modules):
        return None  # find_spec importerait le parent
    spec = importlib.util.find_spec(nom)
    return spec.origin if spec is not None and spec.has_location else None


def _noms(nom: str, globales: dict | None, depuis, niveau: int) -> list[str]:
    """Modules qu'une instruction `import` charge : le nom absolu, ses parents, les sous-modules
    de `from … import`."""
    try:
        absolu = importlib.util.resolve_name("." * niveau + nom, (globales or {}).get("__package__"))
    except (ImportError, ValueError):
        return []
    morceaux = absolu.split(".")
    noms = [".".join(morceaux[: i + 1]) for i in range(len(morceaux))]
    depuis = list(depuis or ())
    if "*" in depuis:  # les sous-modules de __all__ se chargent sans repasser par __import__
        depuis += [x for x in getattr(sys.modules.get(absolu), "__all__", ()) if isinstance(x, str)]
    return noms + [f"{absolu}.{x}" for x in depuis if x != "*"]


def _empreinte(fichier: str) -> str | None:
    try:
        with open(fichier, "rb") as flux:
            return hashlib.sha256(flux.read()).hexdigest()
    except OSError:
        return None


class _Guet:
    """Chercheur placé en tête de `sys.meta_path` : passe chaque fichier trouvé à `noter` avant que
    son code s'exécute, puis laisse les chercheurs suivants charger le module."""

    def __init__(self, noter):
        self._noter = noter

    def find_spec(self, nom, chemin=None, cible=None):
        try:
            spec = importlib.machinery.PathFinder.find_spec(nom, chemin)
            if spec is not None and spec.has_location:
                self._noter(spec.origin)
        except Exception:  # le relevé ne doit jamais changer ce que rend l'import
            pass
        return None


@contextmanager
def relever(empreintes: dict[str, str], dossiers: Sequence[str]):
    """Remplit `empreintes` (fichier → sha256) pour chaque module de `dossiers` (chemins absolus)
    importé pendant le bloc, en cache ou non, import échoué compris. Un module chargé dans le bloc
    est haché avant son exécution : l'empreinte décrit le code exécuté."""
    importer = builtins.__import__
    occupe = threading.local()  # find_spec importe lui-même : ces imports-là ne se relèvent pas
    vus = set()  # noms déjà trouvés : un import répété dans une boucle ne coûte qu'un test
    racines = tuple(os.path.join(os.path.realpath(d), "") for d in dossiers)

    def noter(fichier: str) -> None:
        if fichier in empreintes or not os.path.realpath(fichier).startswith(racines):
            return
        if (somme := _empreinte(fichier)) is not None:
            empreintes[fichier] = somme

    def importer_en_notant(name, globals=None, locals=None, fromlist=(), level=0):
        if getattr(occupe, "oui", False):
            return importer(name, globals, locals, fromlist, level)
        echoue = True
        try:
            module = importer(name, globals, locals, fromlist, level)
            echoue = False
            return module
        finally:
            occupe.oui = True
            try:
                noter_les_fichiers(_noms(name, globals, fromlist, level), echoue)
            except Exception:  # le relevé ne doit jamais changer ce que rend l'import
                pass
            finally:
                occupe.oui = False

    def noter_les_fichiers(noms: list[str], echoue: bool) -> None:
        for nom in noms:
            if nom in vus:
                continue
            fichier = _origine(nom, echoue)
            if fichier is None:
                continue
            vus.add(nom)
            noter(fichier)

    guet = _Guet(noter)
    builtins.__import__ = importer_en_notant
    sys.meta_path.insert(0, guet)
    try:
        yield empreintes
    finally:
        builtins.__import__ = importer
        sys.meta_path.remove(guet)
