"""Hook SessionStart d'agy : injecte la pièce courante et note sa conversation pour l'IDE."""

import fcntl
import json
import os
import re
import sys
from pathlib import Path

NOM = re.compile(r"[a-z][a-z0-9_]{0,63}")
ID_SESSION = re.compile(r"[A-Za-z0-9][A-Za-z0-9_-]{0,127}")
TAILLE_MAXIMALE = 64 * 1024


def _lire_sessions(chemin: Path) -> dict[str, str]:
    try:
        if not chemin.is_file() or chemin.stat().st_size > TAILLE_MAXIMALE:
            return {}
        brut = json.loads(chemin.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    if not isinstance(brut, dict):
        return {}
    return {k: v for k, v in brut.items() if isinstance(k, str) and isinstance(v, str)}


def _enregistrer(chemin: Path, piece: str, session_id: str) -> None:
    dossier = chemin.parent
    dossier.mkdir(parents=True, exist_ok=True)
    verrou = dossier / f".{chemin.name}.lock"
    with verrou.open("a+", encoding="utf-8") as f:
        fcntl.flock(f.fileno(), fcntl.LOCK_EX)
        sessions = _lire_sessions(chemin)
        sessions[piece] = session_id
        temporaire = dossier / f".{chemin.name}.tmp.{os.getpid()}"
        try:
            fd = os.open(temporaire, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            try:
                with os.fdopen(fd, "w", encoding="utf-8") as neuf:
                    neuf.write(json.dumps(sessions, indent=2, sort_keys=True) + "\n")
                    neuf.flush()
                    os.fsync(neuf.fileno())
            except BaseException:
                temporaire.unlink(missing_ok=True)
                raise
            os.replace(temporaire, chemin)
        except OSError:
            temporaire.unlink(missing_ok=True)
            raise


def main() -> int:
    piece = os.environ.get("IRWR_PIECE", "")
    if not NOM.fullmatch(piece):
        print("{}")
        return 0

    try:
        entree = json.loads(sys.stdin.read() or "{}")
    except ValueError:
        entree = {}
    session_id = entree.get("conversationId") if isinstance(entree, dict) else None
    sessions = os.environ.get("IRWR_SESSIONS", "")
    if sessions and isinstance(session_id, str) and ID_SESSION.fullmatch(session_id):
        try:
            _enregistrer(Path(sessions), piece, session_id)
        except OSError:
            pass

    sortie = {
        "injectSteps": [
            {
                "systemMessage": {
                    "systemMessage": f"Ce terminal travaille pieces/{piece}/ (ébauche, pièce ou lot)."
                }
            }
        ]
    }
    print(json.dumps(sortie, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
