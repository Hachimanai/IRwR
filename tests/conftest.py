"""Dépôt jetable commun aux tests de `generer` : jamais `pieces/` ni `out/` du vrai dépôt."""

import fcntl
import json
import shutil
from pathlib import Path

import pytest

from atelier.generer import main

COMMUN = Path(__file__).resolve().parents[1] / "commun"
BANC = Path(__file__).resolve().parent / "ecran"


@pytest.hookimpl(trylast=True)
def pytest_collection_modifyitems(items: list[pytest.Item]) -> None:
    """Le banc d'écran passe en dernier, après tout autre tri : son navigateur, ouvert pour la
    session, garde une boucle asyncio qui ferait échouer l'`asyncio.run` du menu de `generer`."""
    items.sort(key=lambda item: BANC in item.path.parents)

BOITE = """
from build123d import Align, Box, BuildPart, Locations

def construire():
    with BuildPart() as p:
        with Locations({positions}):
            Box({x}, 10, 10, align=(Align.CENTER, Align.CENTER, Align.MIN))
    return p.part
"""


class Depot:
    """`racine/pieces/<nom>/piece.py` ou `scene.py`, sorties dans `racine/out`."""

    def __init__(self, racine):
        self.racine = racine
        self.out = racine / "out"

    def ecrire(self, nom, source):
        fichier = self.racine / "pieces" / nom / "piece.py"
        fichier.parent.mkdir(parents=True, exist_ok=True)
        fichier.write_text(source, encoding="utf-8")
        return fichier

    def boite(self, nom, x=20, positions="(0, 0, 0)"):
        return self.ecrire(nom, BOITE.format(x=x, positions=positions))

    def scene(self, nom, reponse=None, source=None):
        """Une `scene.py` ; pour le faux Blender, la réponse qu'il doit rendre, en JSON."""
        fichier = self.racine / "pieces" / nom / "scene.py"
        fichier.parent.mkdir(parents=True, exist_ok=True)
        fichier.write_text(source if source is not None else json.dumps(reponse), encoding="utf-8")

    def commun(self, **modules):
        """`racine/commun/`, copie du vrai (`atelier` en importe `imprimante`), plus `modules`
        (nom → source). Seul un run lancé depuis `racine` l'importe à la place du vrai."""
        dossier = self.racine / "commun"
        dossier.mkdir(exist_ok=True)
        for fichier in ("__init__.py", "imprimante.py", "jeux.py"):
            shutil.copyfile(COMMUN / fichier, dossier / fichier)
        for nom, source in modules.items():
            (dossier / f"{nom}.py").write_text(source, encoding="utf-8")
        return dossier

    def generer(self, *args, **options):
        return main(list(args), racine=self.racine, **options)

    def fichiers(self, nom):
        return sorted(p.name for p in (self.out / nom).iterdir())

    def etat(self, nom, base=None):
        return json.loads(((base or self.out) / f"{nom}.json").read_text(encoding="utf-8"))

    def log(self, nom):
        return (self.out / f"{nom}.log").read_text(encoding="utf-8")

    def verrou_libre(self, nom):
        with open(self.out / f"{nom}.lock", "a") as verrou:
            try:
                fcntl.flock(verrou, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return False
            return True


@pytest.fixture
def depot(tmp_path):
    return Depot(tmp_path)
