"""Filière Blender : aiguillage de `generer` avec un faux Blender, puis le vrai s'il est installé."""

import hashlib
import json
import shutil
import sys
import textwrap

import pytest
from PIL import Image

from atelier import blender, generer
from atelier.generer import main
from atelier.rendu import VUES

PNG = sorted(f"{vue}.png" for vue in VUES)
CUBE = {
    "type": "MESH",
    "faces": 6,
    "triangles": 12,
    "triangles_stl": 12,
    "parties": 1,
    "aretes_non_manifold": 0,
    "aretes_normales_opposees": 0,
    "volume": 1000.0,
    "boite_min": [-5.0, -5.0, 0.0],
    "boite_max": [5.0, 5.0, 10.0],
}

# Le faux Blender lit la réponse à rendre dans la scène elle-même (du JSON), écrit des exports
# factices et une image par vue, comme `atelier/blender_scene.py`.
FAUX = """#!{python}
import json, sys, time
from pathlib import Path
from PIL import Image

demande = json.loads(Path(sys.argv[sys.argv.index("--") + 1]).read_text())
reponse = json.loads(Path(demande["scene"]).read_text())
racine_attendue = reponse.pop("exiger_racine", None)
if racine_attendue is not None and demande.get("racine") != racine_attendue:
    reponse = {{"erreur": f"racine inattendue : {{demande.get('racine')!r}} != {{racine_attendue!r}}\\n"}}
if reponse.pop("dormir", 0):
    time.sleep(30)
if reponse.pop("planter", False):
    print("Segmentation fault", file=sys.stderr)
    sys.exit(139)
Path(demande["stl"]).write_bytes(b"stl")
Path(demande["blend"]).write_bytes(b"blend")
if reponse.pop("rendre", False):
    reponse["centre"], reponse["rendus"] = [0, 0, 5], {{}}
    for nom in demande["vues"]:
        fichier = Path(demande["rendus"]) / f"{{nom}}.png"
        Image.new("RGBA", (200, 200), (90, 90, 90, 255)).save(fichier)
        reponse["rendus"][nom] = {{"fichier": str(fichier), "emprise": [-5, 5, -5, 5], "cadrage": [-5, 5, -5, 5]}}
Path(demande["reponse"]).write_text(json.dumps(reponse))
"""


@pytest.fixture
def faux_blender(tmp_path, monkeypatch):
    executable = tmp_path / "faux-blender"
    executable.write_text(FAUX.format(python=sys.executable), encoding="utf-8")
    executable.chmod(0o755)
    monkeypatch.setenv("BLENDER", str(executable))
    return executable


def test_succes_exporte_stl_et_blend_avec_les_vues(depot, faux_blender, capsys):
    depot.scene("vase", {"mesures": CUBE, "rendre": True})
    assert depot.generer("vase") == 0
    assert depot.fichiers("vase") == sorted(PNG + ["vase.stl", "vase.blend"])
    assert "maillage Blender" in capsys.readouterr().out
    with Image.open(depot.racine / "out" / "vase" / "dessus.png") as image:
        assert image.convert("L").getextrema()[0] < 100


def test_etat_d_un_run_blender(depot, faux_blender):
    depot.scene("vase", {"mesures": CUBE, "rendre": True})
    assert depot.generer("vase") == 0
    etat = depot.etat("vase")
    assert (etat["etat"], etat["code"]) == ("OK", 0)
    assert etat["dimensions"] == [10.0, 10.0, 10.0] and etat["volume"] == 1000.0
    assert sorted(etat["fichiers"]) == sorted([f"vase/{png}" for png in PNG] + ["vase/vase.stl", "vase/vase.blend"])
    assert list(etat["empreintes"]) == ["pieces/vase/scene.py"]
    assert etat["vues"].keys() == VUES.keys()


def test_etat_d_un_maillage_degenere_reste_du_json_strict(depot, faux_blender):
    depot.scene("vase", {"mesures": CUBE | {"volume": float("nan"), "boite_max": [5.0, 5.0, float("inf")]}})
    depot.generer("vase")
    texte = (depot.racine / "out" / "vase.json").read_text(encoding="utf-8")
    etat = json.loads(texte, parse_constant=lambda constante: pytest.fail(f"{constante} dans l'état"))
    assert etat["volume"] is None and etat["dimensions"] == [10.0, 10.0, None]


@pytest.mark.parametrize(
    ("reponse", "code", "extrait"),
    [
        ({"planter": True}, 1, "sans réponse (code 139)"),
        ({"erreur": "Traceback ...\nValueError: rayon negatif\n"}, 1, "a levé une exception"),
        ({"erreur_usage": "scene.py doit exposer une fonction construire()"}, 2, "construire()"),
    ],
)
def test_etat_d_un_run_blender_en_echec(depot, faux_blender, reponse, code, extrait):
    depot.scene("vase", reponse)
    assert depot.generer("vase") == code
    etat = depot.etat("vase")
    assert (etat["etat"], etat["code"]) == ({1: "ÉCHEC", 2: "erreur d'usage"}[code], code)
    assert extrait in etat["message"]
    assert extrait in (depot.racine / "out" / "vase.log").read_text(encoding="utf-8")


@pytest.mark.parametrize("reponse", [
    {"mesures": CUBE},
    {"erreur": "Traceback ...\nSyntaxError: jeux.py\n"},
    {"erreur_usage": "scene.py doit exposer une fonction construire()"},
])
def test_dependances_rendues_par_blender(depot, faux_blender, reponse):
    racine = depot.racine
    scene = racine / "pieces" / "vase" / "scene.py"
    vus = {racine / "commun" / "jeux.py": "a" * 64, racine / ".venv" / "tiers.py": "b" * 64,
           scene: "c" * 64, racine / "atelier" / "dependances.py": "d" * 64}
    depot.scene("vase", reponse | {"dependances": {str(f): s for f, s in vus.items()}})
    depot.generer("vase")
    assert list(depot.etat("vase")["empreintes"].items())[1:] == [("commun/jeux.py", "a" * 64)]


def test_maillage_ouvert_rien_n_est_exporte(depot, faux_blender, capsys):
    depot.scene("vase", {"mesures": CUBE | {"aretes_non_manifold": 4}, "rendre": True})
    assert depot.generer("vase") == 1
    assert depot.fichiers("vase") == PNG
    assert "non étanche" in capsys.readouterr().out


def test_echec_efface_les_exports_precedents(depot, faux_blender):
    depot.scene("vase", {"mesures": CUBE})
    assert depot.generer("vase") == 0
    depot.scene("vase", {"mesures": CUBE | {"parties": 2}})
    assert depot.generer("vase") == 1
    assert depot.fichiers("vase") == []


def test_construire_leve(depot, faux_blender, capsys):
    depot.scene("vase", {"erreur": "Traceback ...\nValueError: rayon negatif\n"})
    assert depot.generer("vase") == 1
    assert "rayon negatif" in capsys.readouterr().err
    assert depot.fichiers("vase") == []


def test_construire_absent_erreur_d_usage(depot, faux_blender, capsys):
    depot.scene("vase", {"erreur_usage": "scene.py doit exposer une fonction construire()"})
    assert depot.generer("vase") == 2
    assert "construire()" in capsys.readouterr().err


def test_rendu_impossible_n_empeche_pas_l_export(depot, faux_blender, capsys):
    depot.scene("vase", {"mesures": CUBE, "erreur_rendu": "RuntimeError : pas de contexte OpenGL"})
    assert depot.generer("vase") == 0
    assert depot.fichiers("vase") == ["vase.blend", "vase.stl"]
    assert "rendu impossible" in capsys.readouterr().err


def test_blender_plante(depot, faux_blender, capsys):
    depot.scene("vase", {"planter": True})
    assert depot.generer("vase") == 1
    erreur = capsys.readouterr().err
    assert "sans réponse (code 139)" in erreur and "Segmentation fault" in erreur


def test_blender_bloque(depot, faux_blender, tmp_path):
    depot.scene("vase", {"dormir": True})
    travail = tmp_path / "travail"
    travail.mkdir()
    with pytest.raises(blender.BlenderEchoue, match="n'a pas fini"):
        blender.executer(str(faux_blender), depot.racine / "pieces" / "vase" / "scene.py", {}, [], travail, delai=1)


def assert_erreur_d_usage_sans_dossier(depot, extrait):
    """Blender se contrôle sous verrou : l'état dit l'erreur d'usage, et `out/<nom>/` n'est pas créé."""
    etat = depot.etat("vase")
    assert (etat["etat"], etat["code"]) == ("erreur d'usage", 2)
    assert extrait in etat["message"]
    assert not (depot.racine / "out" / "vase").exists()


def test_blender_introuvable(depot, monkeypatch, capsys):
    monkeypatch.delenv("BLENDER", raising=False)
    monkeypatch.setattr(shutil, "which", lambda nom: None)
    depot.scene("vase", {"mesures": CUBE})
    assert depot.generer("vase") == 2
    assert "pacman -S blender" in capsys.readouterr().err
    assert_erreur_d_usage_sans_dossier(depot, "pacman -S blender")


@pytest.mark.parametrize("valeur", ["/nexiste/pas", "/etc/passwd"])
def test_variable_blender_invalide(depot, monkeypatch, capsys, valeur):
    monkeypatch.setenv("BLENDER", valeur)
    depot.scene("vase", {"mesures": CUBE})
    assert depot.generer("vase") == 2
    assert f"BLENDER={valeur}" in capsys.readouterr().err
    assert_erreur_d_usage_sans_dossier(depot, f"BLENDER={valeur}")


def test_deux_filieres_dans_un_dossier(depot, faux_blender, capsys):
    depot.scene("vase", {"mesures": CUBE})
    (depot.racine / "pieces" / "vase" / "piece.py").write_text("def construire():\n    pass\n")
    assert depot.generer("vase") == 2
    assert "piece.py et scene.py" in capsys.readouterr().err


def test_inventaire_voit_les_deux_filieres(depot):
    depot.scene("vase", {})
    (depot.racine / "pieces" / "equerre").mkdir()
    (depot.racine / "pieces" / "equerre" / "piece.py").write_text("")
    assert generer.inventaire(depot.racine) == (["equerre", "vase"], [])


# --- Le vrai Blender -------------------------------------------------------------------------

REEL = pytest.mark.skipif(not shutil.which("blender"), reason="Blender absent de ce poste")

SCENE_CUBE = textwrap.dedent("""
    import bpy

    def construire():
        bpy.ops.mesh.primitive_cube_add(size=20, location=(0, 0, 10))
        return bpy.context.object
""")

SCENE_OUVERTE = textwrap.dedent("""
    import bmesh
    import bpy

    def construire():
        bpy.ops.mesh.primitive_cube_add(size=20, location=(0, 0, 10))
        cube = bpy.context.object
        maillage = bmesh.new()
        maillage.from_mesh(cube.data)
        maillage.faces.ensure_lookup_table()
        bmesh.ops.delete(maillage, geom=[maillage.faces[0]], context="FACES_ONLY")
        maillage.to_mesh(cube.data)
        return cube
""")


@REEL
def test_reel_cube(depot, capsys):
    depot.scene("cube", source=SCENE_CUBE)
    assert depot.generer("cube") == 0, capsys.readouterr().err
    assert depot.fichiers("cube") == sorted(PNG + ["cube.stl", "cube.blend"])
    sortie = capsys.readouterr().out
    assert "20.00 × 20.00 × 20.00 mm, 8.00 cm³" in sortie
    assert "aucun surplomb > 45° ; paroi min 20.00 mm" in sortie
    stl = (depot.racine / "out" / "cube" / "cube.stl").read_bytes()
    assert int.from_bytes(stl[80:84], "little") == 12  # STL binaire : 6 faces carrées, 12 triangles


@REEL
def test_reel_maillage_ouvert(depot, capsys):
    depot.scene("ouvert", source=SCENE_OUVERTE)
    assert depot.generer("ouvert") == 1
    assert "non étanche : 4 arêtes" in capsys.readouterr().out


@REEL
def test_reel_vase_du_depot(tmp_path):
    assert main(["vase_torsade"], sortie=tmp_path) == 0
    dossier = tmp_path / "vase_torsade"
    assert sorted(p.name for p in dossier.iterdir()) == sorted(PNG + ["vase_torsade.stl", "vase_torsade.blend"])
    for nom in PNG:
        with Image.open(dossier / nom) as image:
            assert image.convert("L").getextrema()[0] < 100, f"{nom} est vide"


SCENE_CUBE_AVEC = textwrap.dedent("""
    import bpy

    def construire():
        bpy.ops.mesh.primitive_cube_add(size=20, location=(0, 0, 10))
        cube = bpy.context.object
        {reglage}
        return cube
""")


@REEL
@pytest.mark.parametrize("reglage", ["cube.hide_set(True)", "cube.hide_viewport = True", "cube.scale = (-1, 1, 1)"])
def test_reel_objet_masque_ou_en_miroir(depot, capsys, reglage):
    depot.scene("cube", source=SCENE_CUBE_AVEC.format(reglage=reglage))
    assert depot.generer("cube") == 0, capsys.readouterr().out
    assert "8.00 cm³" in capsys.readouterr().out
    stl = (depot.racine / "out" / "cube" / "cube.stl").read_bytes()
    assert int.from_bytes(stl[80:84], "little") == 12


SCENE_DEPENDANTE = textwrap.dedent("""
    import sys
    from pathlib import Path

    import bpy

    sys.path.append(str(Path(__file__).resolve().parents[2] / ".venv"))
    import tiers
    from commun.jeux import jeu

    def construire():
        bpy.ops.mesh.primitive_cube_add(size=20 + jeu("PLA", "libre") + tiers.ZERO, location=(0, 0, 10))
        return bpy.context.object
""")


@REEL
@pytest.mark.parametrize("casse", [False, True])
def test_reel_dependances_d_une_scene(depot, capsys, casse):
    commun = depot.commun(**({"jeux": "def jeu(materiau, ajustement)\n    return 0.3\n"} if casse else {}))
    (depot.racine / ".venv").mkdir()
    (depot.racine / ".venv" / "tiers.py").write_text("ZERO = 0\n", encoding="utf-8")
    depot.scene("cube", source=SCENE_DEPENDANTE)
    assert depot.generer("cube") == (1 if casse else 0), capsys.readouterr().err
    etat = depot.etat("cube")
    # Ni .venv, ni le Python de Blender, ni atelier/dependances.py : le dépôt seul.
    assert list(etat["empreintes"]) == ["pieces/cube/scene.py", "commun/__init__.py", "commun/jeux.py"]
    assert etat["empreintes"]["commun/jeux.py"] == hashlib.sha256((commun / "jeux.py").read_bytes()).hexdigest()
    if casse:
        assert "SyntaxError" in depot.log("cube")


@REEL
def test_reel_sys_exit_dans_une_scene_garde_les_dependances(depot, capsys):
    depot.commun()
    depot.scene("cube", source="import sys\nfrom commun.jeux import jeu\n\ndef construire():\n    sys.exit(3)\n")
    assert depot.generer("cube") == 1
    etat = depot.etat("cube")
    assert etat["message"].endswith("a levé une exception")
    assert "commun/jeux.py" in etat["empreintes"]
    assert "SystemExit" in depot.log("cube")


def test_sous_piece_et_lot_blender_en_miroir(depot, faux_blender):
    racine = str(depot.racine.resolve())
    depot.scene("mon_lot/gauche", {"mesures": CUBE, "rendre": True, "exiger_racine": racine})
    depot.scene("mon_lot/droite", {"mesures": CUBE, "rendre": True, "exiger_racine": racine})
    assert depot.generer("mon_lot") == 0
    for feuille in ("gauche", "droite"):
        identifiant = f"mon_lot/{feuille}"
        assert depot.fichiers(identifiant) == sorted(PNG + [f"{feuille}.stl", f"{feuille}.blend"])
        etat = depot.etat(identifiant)
        assert (etat["etat"], etat["code"]) == ("OK", 0)
        assert etat["log"] == f"{identifiant}.log"
        assert f"{identifiant}/{feuille}.stl" in etat["fichiers"]
        assert f"{identifiant}/{feuille}.blend" in etat["fichiers"]


@REEL
def test_reel_blender_profondeur_2_importe_lot_et_commun(depot, capsys):
    commun = depot.commun()
    kit = depot.racine / "pieces" / "mon_lot" / "kit.py"
    kit.parent.mkdir(parents=True)
    kit.write_text("from commun.jeux import jeu\nTAILLE = 20 + jeu('PLA', 'libre')\n", encoding="utf-8")
    depot.scene(
        "mon_lot/gauche",
        source=textwrap.dedent("""
            import bpy
            from pieces.mon_lot.kit import TAILLE

            def construire():
                bpy.ops.mesh.primitive_cube_add(size=TAILLE, location=(0, 0, TAILLE / 2))
                return bpy.context.object
        """),
    )
    assert depot.generer("mon_lot/gauche") == 0, capsys.readouterr().err
    etat = depot.etat("mon_lot/gauche")
    assert etat["etat"] == "OK"
    assert etat["dimensions"][0] == pytest.approx(20.3, abs=0.01)
    assert etat["empreintes"]["pieces/mon_lot/kit.py"] == hashlib.sha256(kit.read_bytes()).hexdigest()
    assert etat["empreintes"]["commun/jeux.py"] == hashlib.sha256((commun / "jeux.py").read_bytes()).hexdigest()
