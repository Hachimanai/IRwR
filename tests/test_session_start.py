"""Tests du hook SessionStart d'agy (.agents/hooks/session_start.py)."""

import json
import os
import subprocess
import sys
from pathlib import Path

RACINE = Path(__file__).resolve().parents[1]
HOOK = RACINE / ".agents/hooks/session_start.py"


def _lancer(entree: str, env: dict[str, str]) -> dict:
    complet = {k: v for k, v in os.environ.items() if k not in ("IRWR_PIECE", "IRWR_SESSIONS")}
    complet.update(env)
    res = subprocess.run(
        [sys.executable, str(HOOK)],
        input=entree,
        text=True,
        capture_output=True,
        env=complet,
        check=True,
    )
    return json.loads(res.stdout)


def test_hors_ide_le_hook_ne_fait_rien(tmp_path: Path) -> None:
    sessions = tmp_path / "sessions.json"
    sortie = _lancer(json.dumps({"conversationId": "abc-123"}), {"IRWR_SESSIONS": str(sessions)})
    assert sortie == {}
    assert not sessions.exists()


def test_dans_l_ide_le_hook_injecte_la_piece_et_enregistre_la_session(tmp_path: Path) -> None:
    sessions = tmp_path / "config/sessions.json"
    sortie = _lancer(
        json.dumps({"conversationId": "11111111-2222-4333-8444-555555555555"}),
        {"IRWR_PIECE": "gachette", "IRWR_SESSIONS": str(sessions)},
    )
    assert sortie == {
        "injectSteps": [
            {
                "systemMessage": {
                    "systemMessage": "Ce terminal travaille pieces/gachette/ (ébauche, pièce ou lot)."
                }
            }
        ]
    }
    # Une seconde pièce enrichit le registre sans écraser la première.
    _lancer(
        json.dumps({"conversationId": "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"}),
        {"IRWR_PIECE": "vase_torsade", "IRWR_SESSIONS": str(sessions)},
    )
    assert json.loads(sessions.read_text(encoding="utf-8")) == {
        "gachette": "11111111-2222-4333-8444-555555555555",
        "vase_torsade": "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
    }


def test_un_identifiant_invalide_n_est_pas_enregistre_et_un_fichier_corrompu_se_repare(tmp_path: Path) -> None:
    sessions = tmp_path / "sessions.json"
    sessions.write_text("{corrompu", encoding="utf-8")
    _lancer(
        json.dumps({"conversationId": "--flag-injecte"}),
        {"IRWR_PIECE": "gachette", "IRWR_SESSIONS": str(sessions)},
    )
    assert sessions.read_text(encoding="utf-8") == "{corrompu"
    _lancer(
        json.dumps({"conversationId": "ok-id-42"}),
        {"IRWR_PIECE": "gachette", "IRWR_SESSIONS": str(sessions)},
    )
    assert json.loads(sessions.read_text(encoding="utf-8")) == {"gachette": "ok-id-42"}


def test_un_nom_de_piece_trop_long_est_rejete(tmp_path: Path) -> None:
    sessions = tmp_path / "sessions.json"
    nom_max = "a" * 64
    sortie = _lancer(
        json.dumps({"conversationId": "id-64"}),
        {"IRWR_PIECE": nom_max, "IRWR_SESSIONS": str(sessions)},
    )
    assert sortie == {
        "injectSteps": [
            {
                "systemMessage": {
                    "systemMessage": f"Ce terminal travaille pieces/{nom_max}/ (ébauche, pièce ou lot)."
                }
            }
        ]
    }
    assert json.loads(sessions.read_text(encoding="utf-8")) == {nom_max: "id-64"}

    sortie_trop_long = _lancer(
        json.dumps({"conversationId": "id-65"}),
        {"IRWR_PIECE": "a" * 65, "IRWR_SESSIONS": str(sessions)},
    )
    assert sortie_trop_long == {}
    assert json.loads(sessions.read_text(encoding="utf-8")) == {nom_max: "id-64"}
