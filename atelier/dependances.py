"""Relevé des fichiers qu'une pièce importe pendant son chargement et `construire()`.

Bibliothèque standard seule : importé par `atelier/generer.py` et, dans Blender, par
`atelier/blender_scene.py`. Le tri entre fichiers du dépôt et le reste se fait dans `generer`.
"""

import builtins
import hashlib
import importlib.util
import sys
import threading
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


@contextmanager
def relever(empreintes: dict[str, str]):
    """Remplit `empreintes` (fichier → sha256) pour chaque module importé pendant le bloc, en cache
    ou non, import échoué compris. Le fichier est haché quand on le voit importé pour la première
    fois : l'empreinte décrit le code exécuté. `importlib.import_module` échappe au relevé."""
    importer = builtins.__import__
    occupe = threading.local()  # find_spec importe lui-même : ces imports-là ne se relèvent pas
    vus = set()  # noms déjà trouvés : un import répété dans une boucle ne coûte qu'un test

    def noter(name, globals=None, locals=None, fromlist=(), level=0):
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
            if fichier not in empreintes and (somme := _empreinte(fichier)) is not None:
                empreintes[fichier] = somme

    builtins.__import__ = noter
    try:
        yield empreintes
    finally:
        builtins.__import__ = importer
