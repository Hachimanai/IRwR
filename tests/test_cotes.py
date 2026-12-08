"""Cotes de l'IDE : les cas de `tests/fixtures/contrat/cotes.json`, vérifiés contre `ast`.

Le lecteur Rust (`ide/src/cotes.rs`) lit les mêmes cas : une cote est une affectation
`NOM = …` de niveau module, avant le premier `def`, `class` ou décorateur ; seule une valeur
numérique décimale écrite seule sur sa ligne (commentaire admis) est éditable.
"""

import ast
import json
import math
import re
from pathlib import Path

import pytest

FIXTURE = Path(__file__).with_name("fixtures") / "contrat" / "cotes.json"
CAS = json.loads(FIXTURE.read_text(encoding="utf-8"))["cas"]

NOM_CONSTANTE = re.compile(r"[A-Z][A-Z0-9_]*")
# Saisie admise dans le champ de cote : virgule ou point, signe moins, exposant.
SAISIE = re.compile(r"-?(\d+([.,]\d*)?|[.,]\d+)([eE][+-]?\d+)?", re.ASCII)


def tete(module: ast.Module):
    """Instructions de niveau module avant le premier def, class ou décorateur."""
    for noeud in module.body:
        if isinstance(noeud, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            return
        yield noeud


def _decalages(octets: bytes) -> list[int]:
    """Position en octets du début de chaque ligne (ast compte les colonnes en octets UTF-8)."""
    return [0] + [i + 1 for i, o in enumerate(octets) if o == ord("\n")]


def cotes_selon_ast(source: str) -> list[dict]:
    """Les cotes de la tête de `source`, avec le texte du nombre (`segment`) et de l'expression."""
    octets = source.encode("utf-8")
    debuts = _decalages(octets)
    lignes = source.split("\n")
    trouvees = []
    for noeud in tete(ast.parse(source)):
        if not isinstance(noeud, ast.Assign) or noeud.col_offset != 0:
            continue
        cible = noeud.targets[0]
        if not isinstance(cible, ast.Name) or not NOM_CONSTANTE.fullmatch(cible.id):
            continue
        apres_cible = debuts[cible.end_lineno - 1] + cible.end_col_offset
        egal = octets.index(b"=", apres_cible)
        fin = debuts[noeud.end_lineno - 1] + noeud.end_col_offset
        segment = ast.get_source_segment(source, noeud.value)
        trouvees.append({
            "nom": cible.id,
            "ligne": noeud.lineno,
            "texte": octets[egal + 1:fin].decode("utf-8").strip(" \t\r\x0c\n"),
            "segment": segment,
            "litterale": _litterale(noeud, cible.id, segment, lignes[noeud.lineno - 1]),
        })
    return trouvees


def _litterale(noeud: ast.Assign, nom: str, segment: str, ligne: str) -> bool:
    valeur = noeud.value
    if isinstance(valeur, ast.UnaryOp) and isinstance(valeur.op, ast.USub):
        valeur = valeur.operand
    if not isinstance(valeur, ast.Constant) or type(valeur.value) not in (int, float):
        return False
    if len(noeud.targets) != 1 or noeud.end_lineno != noeud.lineno:
        return False
    if not re.fullmatch(rf"{nom}\s*=\s*{re.escape(segment)}\s*(#.*)?", ligne):
        return False
    try:
        float(segment)
    except ValueError:
        return False
    return True


def saisie_valide(saisie: str) -> bool:
    texte = saisie.strip()
    return bool(SAISIE.fullmatch(texte)) and math.isfinite(float(texte.replace(",", ".")))


def forme_flottante(nombre: str) -> bool:
    return any(c in nombre for c in ".eE")


def test_des_cas_et_des_reecritures():
    assert len(CAS) >= 5
    assert sum(len(cas["reecritures"]) for cas in CAS) >= 40


def test_gachette_est_la_tete_du_depot():
    gachette = next(cas for cas in CAS if cas["nom"] == "gachette")
    source = (Path(__file__).resolve().parents[1] / "pieces/gachette/piece.py").read_text(encoding="utf-8")
    assert gachette["source"] == source


@pytest.mark.parametrize("cas", CAS, ids=[cas["nom"] for cas in CAS])
def test_cotes_comme_ast(cas):
    attendues = [{k: c[k] for k in ("nom", "ligne", "texte", "litterale")} for c in cotes_selon_ast(cas["source"])]
    assert cas["cotes"] == attendues
    for cote in cotes_selon_ast(cas["source"]):
        if cote["litterale"]:
            assert cote["texte"] == cote["segment"]


@pytest.mark.parametrize("cas", CAS, ids=[cas["nom"] for cas in CAS])
def test_reecritures_comme_ast(cas):
    source = cas["source"]
    trouvees = cotes_selon_ast(source)
    for reecriture in cas["reecritures"]:
        constante, ligne, saisie = reecriture["constante"], reecriture["ligne"], reecriture["saisie"]
        cote = next((c for c in trouvees if c["nom"] == constante and c["ligne"] == ligne), None)
        refus = reecriture.get("refus")
        if refus == "introuvable":
            assert cote is None, reecriture
            continue
        assert cote is not None, reecriture
        if refus == "calculée":
            assert not cote["litterale"], reecriture
            continue
        assert cote["litterale"], reecriture
        if refus == "saisie invalide":
            assert not saisie_valide(saisie), reecriture
            continue
        assert refus is None and saisie_valide(saisie), reecriture
        voulue = float(saisie.strip().replace(",", "."))
        attendu = reecriture["attendu"]
        if attendu is None:
            assert ast.literal_eval(cote["segment"]) == voulue, reecriture
            continue
        _verifier_reecriture(source, attendu, cote, saisie, voulue)


def _verifier_reecriture(source: str, attendu: str, cote: dict, saisie: str, voulue: float):
    """`attendu` ne diffère de `source` que par le nombre de la cote, au format de l'original."""
    avant, apres = source.encode("utf-8").split(b"\n"), attendu.encode("utf-8").split(b"\n")
    assert len(avant) == len(apres)
    rang = cote["ligne"] - 1
    assert [l for i, l in enumerate(avant) if i != rang] == [l for i, l in enumerate(apres) if i != rang]
    nouvelle = next(c for c in cotes_selon_ast(attendu) if c["nom"] == cote["nom"] and c["ligne"] == cote["ligne"])
    assert nouvelle["litterale"]
    ancien, neuf = cote["segment"].encode(), nouvelle["segment"].encode()
    debut = avant[rang].index(ancien, len(cote["nom"]))
    assert apres[rang] == avant[rang][:debut] + neuf + avant[rang][debut + len(ancien):]
    assert ast.literal_eval(nouvelle["segment"]) == voulue
    entiere = voulue.is_integer() and not any(c in saisie for c in "eE")
    if entiere:
        assert forme_flottante(nouvelle["segment"]) == forme_flottante(cote["segment"])
    else:
        assert forme_flottante(nouvelle["segment"])
