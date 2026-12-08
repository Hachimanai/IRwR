"""Relevé des fichiers qu'une pièce importe pendant son chargement et `construire()`.

Bibliothèque standard seule : importé par `atelier/generer.py` et, dans Blender, par
`atelier/blender_scene.py`. Le tri entre fichiers du dépôt et le reste se fait dans `generer`.
"""

import builtins
import importlib.util
import sys
import threading
from contextlib import contextmanager


def _origine(nom: str) -> str | None:
    """Fichier du module `nom` : celui chargé, ou celui qu'un import échoué a tenté, sans rien exécuter."""
    module = sys.modules.get(nom)
    if module is not None:
        return getattr(module, "__file__", None)
    parent = nom.rpartition(".")[0]
    if parent and parent not in sys.modules:
        return None  # find_spec importerait le parent
    try:
        spec = importlib.util.find_spec(nom)
    except (ImportError, ValueError):
        return None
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
    return noms + [f"{absolu}.{x}" for x in depuis or () if x != "*"]


@contextmanager
def relever(charges: set[str]):
    """Note dans `charges` le fichier de chaque module importé pendant le bloc, qu'il soit déjà en
    cache ou non, import échoué compris. `importlib.import_module` échappe au relevé."""
    importer = builtins.__import__
    occupe = threading.local()  # find_spec importe lui-même : ces imports-là ne se relèvent pas

    def noter(name, globals=None, locals=None, fromlist=(), level=0):
        if getattr(occupe, "oui", False):
            return importer(name, globals, locals, fromlist, level)
        try:
            return importer(name, globals, locals, fromlist, level)
        finally:
            occupe.oui = True
            try:
                charges.update(f for f in map(_origine, _noms(name, globals, fromlist, level)) if f)
            finally:
                occupe.oui = False

    builtins.__import__ = noter
    try:
        yield charges
    finally:
        builtins.__import__ = importer
