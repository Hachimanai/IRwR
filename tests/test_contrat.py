"""Contrat de `generer` avec l'IDE : verrou, état `out/<nom>.json`, `.log`, arrêt ; un vrai run
produit la forme des exemples de `tests/fixtures/contrat/`, lus aussi par Rust.
"""

import builtins
import hashlib
import io
import json
import os
import select
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

import pytest

from atelier import dependances, generer
from atelier.generer import NOM, main
from atelier.rendu import VUES

DEPOT = Path(__file__).resolve().parents[1]
FIXTURES = Path(__file__).with_name("fixtures") / "contrat"
DELAI = 120  # secondes : un run bloqué fait échouer le test au lieu de le pendre

# Pièce qui annonce le verrou pris par la FIFO `pret`, puis attend que le test ouvre et ferme
# `suite`, déjà ouverte en lecture. Sans SYNCHRO dans l'environnement, elle n'attend pas.
SYNCHRONISEE = """
import os, select
from build123d import Align, Box

def construire():
    print("construire commence", flush=True)
    synchro = os.environ.get("SYNCHRO")
    if synchro:
        suite = os.open(os.path.join(synchro, "suite"), os.O_RDONLY | os.O_NONBLOCK)
        open(os.path.join(synchro, "pret"), "w").close()
        select.select([suite], [], [])
    return Box(20, 10, 10, align=(Align.CENTER, Align.CENTER, Align.MIN))
"""

# Un run en sous-processus, sur un dépôt jetable : la CLI ne prend ni racine ni sortie.
LANCER = "import sys; from pathlib import Path; from atelier.generer import main; sys.exit(main([sys.argv[1]], racine=Path(sys.argv[2])))"


def genre(valeur):
    if isinstance(valeur, bool):
        return "booléen"
    if isinstance(valeur, (int, float)):
        return "nombre"
    return type(valeur).__name__


def meme_forme(reel, modele) -> bool:
    """Mêmes clés à chaque niveau, mêmes types JSON (`null` compris). Dans une liste, chaque
    élément du run et de l'exemple a la forme du premier élément de l'exemple."""
    if isinstance(reel, dict) and isinstance(modele, dict):
        return reel.keys() == modele.keys() and all(meme_forme(reel[k], modele[k]) for k in reel)
    if isinstance(reel, list) and isinstance(modele, list):
        return all(meme_forme(x, modele[0]) for x in reel + modele) if modele else not reel
    return genre(reel) == genre(modele)


def test_meme_forme_regarde_les_elements_des_listes():
    assert meme_forme({"l": [1, 2.5]}, {"l": [3]})
    assert not meme_forme({"l": ["texte"]}, {"l": [3]})
    assert not meme_forme({"l": [{"a": 1}]}, {"l": [{"a": 1, "b": 2}]})
    assert not meme_forme({"l": [1]}, {"l": []})
    assert not meme_forme({"l": None}, {"l": [1]})


def exemple(nom):
    return json.loads((FIXTURES / "etats" / f"{nom}.json").read_text(encoding="utf-8"))


def empreintes_valides(empreintes) -> bool:
    """`empreintes` : chemin relatif à la racine du dépôt → sha256 en hexadécimal ; vide quand la
    source n'a pas pu être lue."""
    return all(
        isinstance(chemin, str) and not chemin.startswith("/") and len(somme) == 64 and int(somme, 16) >= 0
        for chemin, somme in empreintes.items()
    )


def assert_comme_l_exemple(etat, nom_exemple):
    attendu = exemple(nom_exemple)
    assert (etat["version"], etat["etat"], etat["code"]) == (attendu["version"], attendu["etat"], attendu["code"])
    # Les clés d'`empreintes` sont des chemins, pas des champs : elles se vérifient à part.
    assert empreintes_valides(etat["empreintes"]) and empreintes_valides(attendu["empreintes"])
    assert bool(etat["empreintes"]) == bool(attendu["empreintes"])
    reel, modele = {**etat, "empreintes": {}}, {**attendu, "empreintes": {}}
    assert meme_forme(reel, modele), f"forme différente de {nom_exemple}.json :\n{json.dumps(etat, indent=1)}"


# -- Exemples de tests/fixtures/contrat/ ------------------------------------------------------


def test_un_exemple_par_etat():
    etats = {exemple(f.stem)["etat"] for f in (FIXTURES / "etats").glob("*.json")}
    assert len(list((FIXTURES / "etats").glob("*.json"))) == 8  # ÉCHEC : par un contrôle, par une exception, source disparue
    assert etats == {"en cours", "OK", "AVERTISSEMENT", "ÉCHEC", "interrompu", "erreur d'usage"}


def test_exemples_de_meme_forme_entre_eux():
    exemples = [exemple(f.stem) for f in sorted((FIXTURES / "etats").glob("*.json"))]
    assert all(e["version"] == generer.VERSION_ETAT for e in exemples)
    assert all(e.keys() == exemples[0].keys() for e in exemples)
    directions = {vue: [list(d), list(h)] for vue, (d, h, _) in VUES.items()}
    assert all(e["vues"] == (None if e["etat"] == "en cours" else directions) for e in exemples)


def test_noms_valides_et_invalides():
    noms = json.loads((FIXTURES / "noms.json").read_text(encoding="utf-8"))
    assert noms["valides"] and noms["invalides"]
    assert noms["ids_valides"] and noms["ids_invalides"]
    for nom in noms["valides"]:
        assert NOM.fullmatch(nom), nom
    for nom in noms["invalides"]:
        assert not NOM.fullmatch(nom), nom
    assert not NOM.fullmatch("a" * 65)
    for identifiant in noms["ids_valides"]:
        assert generer.id_valide(identifiant), identifiant
    for identifiant in noms["ids_invalides"]:
        assert not generer.id_valide(identifiant), identifiant


def test_ok_comme_l_exemple(depot):
    depot.boite("alpha")
    assert depot.generer("alpha") == 0
    assert_comme_l_exemple(depot.etat("alpha"), "ok")


def test_avertissement_comme_l_exemple(depot):
    depot.boite("haute", positions="(0, 0, 5)")
    assert depot.generer("haute") == 0
    etat = depot.etat("haute")
    assert_comme_l_exemple(etat, "avertissement")
    assert any(e["niveau"] == "AVERTISSEMENT" for e in etat["ecarts"])


def test_echec_comme_l_exemple(depot):
    depot.boite("geante", x=300)
    assert depot.generer("geante") == 1
    etat = depot.etat("geante")
    assert_comme_l_exemple(etat, "echec")
    assert etat["message"] == "rien n'est exporté"
    assert sorted(etat["fichiers"]) == sorted(f"geante/{vue}.png" for vue in VUES)


def test_echec_par_exception_comme_l_exemple(depot):
    depot.ecrire("casse", "def construire():\n    raise RuntimeError('cote negative')\n")
    assert depot.generer("casse") == 1
    etat = depot.etat("casse")
    assert_comme_l_exemple(etat, "echec_exception")
    assert (etat["dimensions"], etat["volume"], etat["fichiers"]) == (None, None, [])
    assert etat["message"].endswith("a levé une exception")


def test_erreur_d_usage_sous_verrou_comme_l_exemple(depot):
    depot.ecrire("vide", "def construir():\n    pass\n")
    assert depot.generer("vide") == 2
    etat = depot.etat("vide")
    assert_comme_l_exemple(etat, "erreur_usage")
    assert "construire()" in etat["message"]


def test_interrompu_comme_l_exemple(depot):
    depot.ecrire("coupee", "def construire():\n    raise KeyboardInterrupt\n")
    assert depot.generer("coupee") == 130
    assert_comme_l_exemple(depot.etat("coupee"), "interrompu")
    assert "interrompu" in depot.log("coupee")


def test_en_cours_comme_l_exemple(depot):
    copie = depot.racine / "copie.json"
    depot.ecrire("lente", f"""
import shutil
from build123d import Box, Align

def construire():
    shutil.copyfile({str(depot.out / "lente.json")!r}, {str(copie)!r})
    return Box(10, 10, 10, align=(Align.CENTER, Align.CENTER, Align.MIN))
""")
    assert depot.generer("lente") == 0
    etat = json.loads(copie.read_text(encoding="utf-8"))
    assert_comme_l_exemple(etat, "en_cours")
    assert etat["groupe"] == os.getpgid(0)
    assert etat["code"] is None and etat["fin"] is None


# -- Champs de l'état --------------------------------------------------------------------------


def test_etat_final_ok(depot):
    source = depot.boite("alpha")
    assert depot.generer("alpha") == 0
    etat = depot.etat("alpha")
    assert etat["empreintes"] == {"pieces/alpha/piece.py": hashlib.sha256(source.read_bytes()).hexdigest()}
    assert etat["dimensions"] == [20.0, 10.0, 10.0] and etat["volume"] == 2000.0
    assert {"alpha/alpha.step", "alpha/alpha.stl", "alpha/face.png"} <= set(etat["fichiers"])
    assert all((depot.out / f).is_file() for f in etat["fichiers"])
    assert etat["log"] == "alpha.log" and etat["groupe"] == os.getpgid(0)
    assert etat["debut"] <= etat["fin"]
    assert not (depot.out / "alpha.json.tmp").exists()
    assert depot.verrou_libre("alpha")


def test_vues_tirees_de_vues(depot):
    depot.boite("alpha")
    depot.generer("alpha")
    assert depot.etat("alpha")["vues"] == {vue: [list(d), list(h)] for vue, (d, h, _) in VUES.items()}


def test_exception_dans_un_export(depot, monkeypatch):
    def export_casse(piece, chemin):
        raise OSError("disque plein")

    monkeypatch.setattr(generer, "export_stl", export_casse)
    depot.boite("alpha")
    assert depot.generer("alpha") == 1
    etat = depot.etat("alpha")
    assert (etat["etat"], etat["code"]) == ("ÉCHEC", 1)
    assert "OSError" in etat["message"] and "disque plein" in etat["message"]
    assert "disque plein" in depot.log("alpha")
    assert depot.verrou_libre("alpha")


def test_system_exit_dans_construire(depot):
    depot.ecrire("sortie", "import sys\n\ndef construire():\n    sys.exit(3)\n")
    assert depot.generer("sortie") == 1
    etat = depot.etat("sortie")
    assert (etat["etat"], etat["code"]) == ("ÉCHEC", 1)
    assert "SystemExit" in depot.log("sortie")


def test_trace_d_un_echec_dans_le_log(depot, capsys):
    depot.ecrire("casse", "def construire():\n    raise RuntimeError('cote negative')\n")
    assert depot.generer("casse") == 1
    log = depot.log("casse")
    assert "Traceback" in log and "cote negative" in log and "ÉCHEC" in log
    assert log == capsys.readouterr().err  # rien sur stdout : le .log est la sortie entière


class TerminalFerme:
    def write(self, texte):
        raise BrokenPipeError

    def flush(self):
        raise BrokenPipeError


def test_terminal_ferme_l_etat_final_s_ecrit(depot, monkeypatch):
    monkeypatch.setattr(generer.sys, "stdout", TerminalFerme())
    monkeypatch.setattr(generer.sys, "stderr", TerminalFerme())
    depot.ecrire("casse", "def construire():\n    raise RuntimeError('cote negative')\n")
    assert depot.generer("casse") == 1
    etat = depot.etat("casse")
    assert (etat["etat"], etat["code"]) == ("ÉCHEC", 1)
    assert "cote negative" in depot.log("casse")
    assert depot.verrou_libre("casse")


def terminal_strict(monkeypatch):
    """stdout et stderr qui lèvent sur un texte hors UTF-8, comme un stdout réel. Posés dans le test :
    la capture de pytest remet ses flux avant l'appel."""
    flux = [io.TextIOWrapper(io.BytesIO(), encoding="utf-8", write_through=True) for _ in range(2)]
    monkeypatch.setattr(sys, "stdout", flux[0])
    monkeypatch.setattr(sys, "stderr", flux[1])
    return flux


def test_texte_hors_utf8_l_etat_final_s_ecrit(depot, tmp_path, monkeypatch):
    terminal_strict(monkeypatch)
    depot = type(depot)(tmp_path / os.fsdecode(b"d\xff"))  # la trace et le message d'ÉCHEC citent ce chemin
    depot.ecrire("casse", "def construire():\n    raise RuntimeError('cote negative')\n")
    assert depot.generer("casse") == 1
    brut = (depot.out / "casse.json").read_bytes()
    assert b"\\udc" not in brut  # ni surrogat échappé, refusé par un lecteur JSON strict
    etat = json.loads(brut.decode("utf-8"))
    assert_comme_l_exemple(etat, "echec_exception")
    assert "/d?/pieces/casse/piece.py" in etat["message"]
    assert not (depot.out / "casse.json.tmp").exists()


def test_texte_hors_utf8_de_la_piece_dans_le_log_et_le_terminal(depot, monkeypatch):
    sortie, erreur = terminal_strict(monkeypatch)
    depot.ecrire("bavarde", "import sys\nfrom build123d import Box\n\ndef construire():\n"
                            "    print('x\\udcffy')\n    sys.stderr.write('z\\udcfft\\n')\n    return Box(10, 10, 10)\n")
    assert depot.generer("bavarde") == 0
    assert "x\\udcffy" in depot.log("bavarde") and "z\\udcfft" in depot.log("bavarde")
    assert b"x\\udcffy" in sortie.buffer.getvalue() and b"z\\udcfft" in erreur.buffer.getvalue()


def test_writelines_recopie_dans_le_log(depot):
    depot.ecrire("bavarde", "import sys\nfrom build123d import Box\n\ndef construire():\n"
                            "    sys.stdout.writelines(['ligne une\\n', 'ligne deux\\n'])\n    return Box(10, 10, 10)\n")
    depot.generer("bavarde")
    assert "ligne une\nligne deux\n" in depot.log("bavarde")


def test_source_disparue_pendant_l_attente_du_verrou(depot, monkeypatch):
    run = generer._run

    def apres_l_attente(nom, chemin, racine, base):
        chemin.unlink()
        return run(nom, chemin, racine, base)

    monkeypatch.setattr(generer, "_run", apres_l_attente)
    depot.boite("partie")
    assert depot.generer("partie") == 1
    assert_comme_l_exemple(depot.etat("partie"), "echec_source_disparue")
    assert depot.verrou_libre("partie")


def test_interruption_efface_le_message_d_un_echec(depot, monkeypatch):
    def echec_puis_signal(nom, chemin, racine, dossier, etat):
        generer._echec(etat, "rien n'est exporté")
        raise KeyboardInterrupt

    monkeypatch.setattr(generer, "_generer", echec_puis_signal)
    depot.boite("alpha")
    assert depot.generer("alpha") == 130
    assert_comme_l_exemple(depot.etat("alpha"), "interrompu")
    assert depot.etat("alpha")["message"] is None


def test_log_sur_un_disque_plein_l_etat_final_s_ecrit(depot):
    # /dev/full rend ENOSPC à chaque écriture, comme un disque plein.
    depot.boite("pleine")
    depot.out.mkdir(exist_ok=True)
    (depot.out / "pleine.log").symlink_to("/dev/full")
    assert depot.generer("pleine") == 0
    assert depot.etat("pleine")["etat"] == "OK"
    assert not (depot.out / "pleine.json.tmp").exists()
    assert depot.verrou_libre("pleine")


@pytest.mark.parametrize("ou", ["ouverture du log", "copie des flux", "état en cours"])
def test_signal_avant_le_run_donne_interrompu(depot, monkeypatch, ou):
    flux = sys.stdout, sys.stderr
    if ou == "état en cours":
        ecrire = generer._ecrire_etat

        def ecrire_puis_signal(base, nom, etat):
            ecrire(base, nom, etat)
            if etat["etat"] == generer.EN_COURS:
                raise KeyboardInterrupt

        monkeypatch.setattr(generer, "_ecrire_etat", ecrire_puis_signal)
    elif ou == "ouverture du log":
        def ouvrir(chemin, *args, **options):
            if str(chemin).endswith(".log"):
                raise KeyboardInterrupt
            return open(chemin, *args, **options)

        monkeypatch.setattr(generer, "open", ouvrir, raising=False)
    else:
        class Copie(generer._Copie):
            def __init__(self, flux, log):
                if flux is sys.__stderr__ or flux is flux_d_erreur[0]:
                    raise KeyboardInterrupt
                super().__init__(flux, log)

        flux_d_erreur = [sys.stderr]
        monkeypatch.setattr(generer, "_Copie", Copie)
    depot.boite("alpha")
    assert depot.generer("alpha") == 130
    etat = depot.etat("alpha")
    # Avant la lecture de la source, `empreintes` reste vide, comme une source disparue.
    lue = {"pieces/alpha/piece.py"} if ou == "état en cours" else set()
    assert (etat["etat"], etat["code"], etat["message"]) == ("interrompu", 130, None)
    assert set(etat["empreintes"]) == lue
    assert (sys.stdout, sys.stderr) == flux
    assert depot.verrou_libre("alpha")


def test_log_recopie_stdout_et_stderr(depot, capsys):
    depot.boite("geante", x=300)
    depot.generer("geante")
    sortie = capsys.readouterr()
    log = depot.log("geante")
    assert "geante : 300.00 × 10.00 × 10.00 mm" in sortie.out and "geante : 300.00 × 10.00 × 10.00 mm" in log
    assert "rien n'est exporté" in sortie.err and "rien n'est exporté" in log


def test_log_remplace_a_chaque_run(depot):
    depot.ecrire("casse", "def construire():\n    raise RuntimeError('premier')\n")
    depot.generer("casse")
    depot.boite("casse")
    depot.generer("casse")
    assert "premier" not in depot.log("casse")


def test_verrou_etat_et_log_suivent_sortie(depot, tmp_path):
    depot.boite("alpha")
    ailleurs = tmp_path / "ailleurs"
    assert depot.generer("alpha", sortie=ailleurs) == 0
    assert {p.name for p in ailleurs.iterdir()} == {"alpha", "alpha.json", "alpha.lock", "alpha.log"}
    assert depot.etat("alpha", base=ailleurs)["etat"] == "OK"
    assert not depot.out.exists()


def test_gestionnaires_de_signaux_restaures(depot):
    avant = signal.getsignal(signal.SIGTERM), signal.getsignal(signal.SIGINT)
    depot.boite("alpha")
    depot.generer("alpha")
    assert (signal.getsignal(signal.SIGTERM), signal.getsignal(signal.SIGINT)) == avant


def test_hors_du_fil_principal(depot):
    depot.boite("alpha")
    codes = []
    fil = threading.Thread(target=lambda: codes.append(depot.generer("alpha")))
    fil.start()
    fil.join(DELAI)
    assert codes == [0]


# -- Dépendances : fichiers de pieces/ et commun/ importés par la pièce ------------------------


def sha(fichier):
    return hashlib.sha256(fichier.read_bytes()).hexdigest()


def generer_a_part(depot, nom, **env):
    """Un run dans un processus neuf (`sys.modules` vierge), lancé depuis le dépôt jetable : il
    importe le `commun/` de ce dépôt, pas le vrai."""
    environnement = {k: v for k, v in os.environ.items() if k not in ("SYNCHRO", "PYTHONPATH")} | env
    fini = subprocess.run([sys.executable, "-c", LANCER, nom, str(depot.racine)], cwd=depot.racine,
                          env=environnement, capture_output=True, text=True, timeout=DELAI)
    return fini.returncode, depot.etat(nom)


def test_dependances_de_commun_et_leurs_empreintes(depot):
    commun = depot.commun()
    tiers = depot.racine / ".venv" / "lib" / "site-packages"
    tiers.mkdir(parents=True)
    (tiers / "tiers.py").write_text("LARGEUR = 20\n", encoding="utf-8")
    source = depot.ecrire("cale", """
import tiers
from build123d import Align, Box
from commun.imprimante import VOLUME_BUSE_PRINCIPALE  # déjà en cache : atelier l'importe
from commun.jeux import jeu

def construire():
    return Box(tiers.LARGEUR + jeu("PLA", "libre"), 10, 10, align=(Align.CENTER, Align.CENTER, Align.MIN))
""")
    code, etat = generer_a_part(depot, "cale", PYTHONPATH=str(tiers))
    assert code == 0
    # La source d'abord, puis pieces/** et commun/** triés ; ni .venv, ni build123d, ni atelier.
    assert list(etat["empreintes"].items()) == [
        ("pieces/cale/piece.py", sha(source)),
        ("commun/__init__.py", sha(commun / "__init__.py")),
        ("commun/imprimante.py", sha(commun / "imprimante.py")),
        ("commun/jeux.py", sha(commun / "jeux.py")),
    ]
    assert etat["dimensions"][0] == 20.3
    assert_comme_l_exemple(etat, "ok")


def test_import_echoue_reste_dans_les_dependances(depot):
    commun = depot.commun(jeux="def jeu(materiau, ajustement)\n    return 0.3\n")  # SyntaxError
    kit = depot.racine / "pieces" / "outillage" / "kit.py"  # un module partagé, pas une pièce
    kit.parent.mkdir(parents=True)
    kit.write_text("from commun.jeux import jeu\n", encoding="utf-8")
    depot.ecrire("cale", "from pieces.outillage.kit import jeu\n\ndef construire():\n    pass\n")
    code, etat = generer_a_part(depot, "cale")
    assert code == 1
    assert_comme_l_exemple(etat, "echec_exception")
    assert etat["empreintes"]["commun/jeux.py"] == sha(commun / "jeux.py")
    assert etat["empreintes"]["pieces/outillage/kit.py"] == sha(kit)
    assert "SyntaxError" in depot.log("cale")


def test_releve_garde_pieces_et_commun_hors_la_source(tmp_path):
    racine = tmp_path / "depot"
    source = racine / "pieces" / "cale" / "piece.py"
    gardes = {racine / "commun" / "jeux.py": "a" * 64, racine / "pieces" / "outillage" / "kit.py": "b" * 64}
    ecartes = [racine / ".venv" / "lib" / "site-packages" / "tiers.py", racine / "atelier" / "outil.py",
               racine / "piece_seule.py", tmp_path / "ailleurs" / "commun" / "jeux.py", source]
    etat = {"empreintes": {"pieces/cale/piece.py": "source"}}
    generer._noter_dependances(etat, racine, source, {str(f): s for f, s in gardes.items()} | {str(f): "c" * 64 for f in ecartes})
    assert etat["empreintes"] == {"pieces/cale/piece.py": "source", "commun/jeux.py": "a" * 64, "pieces/outillage/kit.py": "b" * 64}


def test_empreinte_prise_a_l_import(depot):
    # Un fichier enregistré pendant le run : l'état garde l'empreinte de la version exécutée.
    commun = depot.commun()
    importe = sha(commun / "jeux.py")
    depot.ecrire("cale", f"""
from build123d import Align, Box
from commun.jeux import jeu

def construire():
    with open({str(commun / "jeux.py")!r}, "a") as fichier:
        fichier.write("# enregistré pendant le run\\n")
    return Box(20, 10, 10, align=(Align.CENTER, Align.CENTER, Align.MIN))
""")
    code, etat = generer_a_part(depot, "cale")
    assert code == 0
    assert sha(commun / "jeux.py") != importe
    assert etat["empreintes"]["commun/jeux.py"] == importe


def test_empreinte_prise_avant_l_execution_du_module(depot):
    # Un module enregistré pendant son propre import : l'état garde l'empreinte du code exécuté.
    commun = depot.commun(outils=f"with open(__file__, 'a') as fichier:\n    fichier.write('# enregistré\\n')\n")
    importe = sha(commun / "outils.py")
    depot.ecrire("cale", """
from build123d import Align, Box
from commun import outils

def construire():
    return Box(20, 10, 10, align=(Align.CENTER, Align.CENTER, Align.MIN))
""")
    code, etat = generer_a_part(depot, "cale")
    assert code == 0
    assert sha(commun / "outils.py") != importe
    assert etat["empreintes"]["commun/outils.py"] == importe


def test_releve_ne_hache_que_les_dossiers_donnes(tmp_path, monkeypatch):
    dossier = tmp_path / "commun_releve"
    dossier.mkdir()
    (dossier / "module_releve.py").write_text("VALEUR = 1\n", encoding="utf-8")
    (tmp_path / "module_tiers.py").write_text("VALEUR = 2\n", encoding="utf-8")
    monkeypatch.syspath_prepend(str(dossier))
    monkeypatch.syspath_prepend(str(tmp_path))
    haches = []
    empreinte = dependances._empreinte
    monkeypatch.setattr(dependances, "_empreinte", lambda f: haches.append(f) or empreinte(f))
    empreintes = {}
    with dependances.relever(empreintes, [str(dossier)]):
        import module_releve
        import module_tiers
        import json.decoder
    assert module_releve.VALEUR + module_tiers.VALEUR == 3
    assert list(empreintes) == [str(dossier / "module_releve.py")]
    assert haches == [str(dossier / "module_releve.py")]
    for nom in ("module_releve", "module_tiers"):
        monkeypatch.delitem(sys.modules, nom)


def test_sous_module_et_import_relatif_releves(depot):
    commun = depot.commun()
    outillage = depot.racine / "pieces" / "outillage"
    outillage.mkdir(parents=True)
    (outillage / "mesures.py").write_text("LARGEUR = 20\n", encoding="utf-8")
    (outillage / "kit.py").write_text("from .mesures import LARGEUR\nfrom .gabarits import *\n", encoding="utf-8")
    (outillage / "gabarits").mkdir()
    (outillage / "gabarits" / "__init__.py").write_text("__all__ = ['equerre']\n", encoding="utf-8")
    (outillage / "gabarits" / "equerre.py").write_text("", encoding="utf-8")
    depot.ecrire("cale", """
from build123d import Align, Box
from commun import jeux
from pieces.outillage import kit

def construire():
    return Box(kit.LARGEUR + jeux.jeu("PLA", "libre"), 10, 10, align=(Align.CENTER, Align.CENTER, Align.MIN))
""")
    code, etat = generer_a_part(depot, "cale")
    assert code == 0
    assert list(etat["empreintes"])[1:] == ["commun/__init__.py", "commun/jeux.py",
                                            "pieces/outillage/gabarits/__init__.py",
                                            "pieces/outillage/gabarits/equerre.py",
                                            "pieces/outillage/kit.py", "pieces/outillage/mesures.py"]
    assert etat["empreintes"]["commun/jeux.py"] == sha(commun / "jeux.py")


@pytest.mark.parametrize(("corps", "code", "nom_exemple"), [
    ("def construir():\n    pass\n", 2, "erreur_usage"),
    ("def construire():\n    raise KeyboardInterrupt\n", 130, "interrompu"),
])
def test_dependances_gardees_sans_piece(depot, corps, code, nom_exemple):
    commun = depot.commun()
    depot.ecrire("cale", "from commun.jeux import jeu\n\n" + corps)
    assert generer_a_part(depot, "cale")[0] == code
    etat = depot.etat("cale")
    assert_comme_l_exemple(etat, nom_exemple)
    assert etat["empreintes"]["commun/jeux.py"] == sha(commun / "jeux.py")


def test_releve_qui_leve_ne_change_pas_l_import(monkeypatch):
    def casse(nom, echoue):
        raise RuntimeError("relevé cassé")

    monkeypatch.setattr(dependances, "_origine", casse)
    with dependances.relever({}, []):
        import json as module
        with pytest.raises(ModuleNotFoundError):
            import module_qui_n_existe_pas
    assert module is json


@pytest.mark.parametrize("corps", ["return Box(10, 10, 10)", "raise RuntimeError('cote negative')"])
def test_crochet_d_import_retire_apres_le_run(depot, corps):
    avant = builtins.__import__
    depot.ecrire("cale", f"from build123d import Box\n\ndef construire():\n    {corps}\n")
    depot.generer("cale")
    assert builtins.__import__ is avant


# -- Sous-processus : verrou partagé, arrêt par signal -----------------------------------------


def fifos(dossier):
    dossier.mkdir()
    for nom in ("pret", "suite"):
        os.mkfifo(dossier / nom)
    return dossier


def attendre_pret(synchro, processus):
    """Rend la main quand le run tient le verrou et attend dans construire()."""
    fd = os.open(synchro / "pret", os.O_RDONLY | os.O_NONBLOCK)
    try:
        prets = select.select([fd], [], [], DELAI)[0]
    finally:
        os.close(fd)
    assert prets, f"le run n'est jamais entré dans construire() (code {processus.poll()})"


def liberer(synchro):
    fd = os.open(synchro / "suite", os.O_WRONLY | os.O_NONBLOCK)  # ENXIO si le run ne l'attend plus
    os.close(fd)


def lire_jusqu_a(flux, motif, processus):
    lu, fin = b"", time.monotonic() + DELAI
    while motif.encode() not in lu:
        assert time.monotonic() < fin and select.select([flux], [], [], fin - time.monotonic())[0], lu.decode()
        morceau = os.read(flux.fileno(), 4096)
        assert morceau, f"{lu.decode()} (code {processus.poll()})"
        lu += morceau
    return lu.decode()


def arreter(processus):
    """Tue tout le groupe du run (`uv` et son python) s'il vit encore, puis rend ses sorties."""
    try:
        os.killpg(processus.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    return processus.communicate(timeout=DELAI)


def lancer(depot, nom, synchro=None, uv=False):
    environnement = dict(os.environ)
    environnement.pop("SYNCHRO", None)
    if synchro:
        environnement["SYNCHRO"] = str(synchro)
    commande = ["uv", "run", "--no-sync", "python"] if uv else [sys.executable]
    return subprocess.Popen([*commande, "-c", LANCER, nom, str(depot.racine)], cwd=DEPOT, env=environnement,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)


def test_deux_runs_simultanes_le_second_attend(depot, tmp_path):
    depot.ecrire("piece", SYNCHRONISEE)
    synchro = fifos(tmp_path / "synchro")
    premier = lancer(depot, "piece", synchro)
    try:
        attendre_pret(synchro, premier)
        second = lancer(depot, "piece")
        try:
            assert "generer : piece est déjà en cours de génération, attente…" in lire_jusqu_a(second.stderr, "attente", second)
            # Le second attend sans toucher à l'état ni au .log du premier.
            etat = depot.etat("piece")
            assert (etat["etat"], etat["groupe"]) == ("en cours", premier.pid)
            assert "construire commence" in depot.log("piece")
            assert second.poll() is None
            liberer(synchro)
            assert premier.wait(DELAI) == 0
            assert second.wait(DELAI) == 0
        finally:
            arreter(second)
    finally:
        arreter(premier)
    etat = depot.etat("piece")
    assert (etat["etat"], etat["groupe"]) == ("OK", second.pid)
    assert depot.verrou_libre("piece")


@pytest.mark.parametrize("signe", [signal.SIGTERM, signal.SIGINT])
def test_signal_au_groupe_d_un_vrai_uv_run(depot, tmp_path, signe):
    # `uv run` relaie au processus le signal qu'il reçoit de son groupe : python le voit deux fois.
    depot.ecrire("piece", SYNCHRONISEE)
    synchro = fifos(tmp_path / "synchro")
    run = lancer(depot, "piece", synchro, uv=True)
    try:
        attendre_pret(synchro, run)
        en_cours = depot.etat("piece")
        assert (en_cours["etat"], en_cours["groupe"]) == ("en cours", os.getpgid(run.pid))
        os.killpg(run.pid, signe)
        assert run.wait(DELAI) == 130
    finally:
        _, erreur = arreter(run)
    etat = depot.etat("piece")
    assert (etat["etat"], etat["code"]) == ("interrompu", 130)
    assert_comme_l_exemple(etat, "interrompu")
    assert_comme_l_exemple(en_cours, "en_cours")
    assert "Traceback" not in erreur.decode()
    assert not (depot.out / "piece.json.tmp").exists()
    assert depot.verrou_libre("piece")


def test_signal_pendant_l_attente_du_verrou_ne_touche_a_rien(depot, tmp_path):
    depot.ecrire("piece", SYNCHRONISEE)
    synchro = fifos(tmp_path / "synchro")
    premier = lancer(depot, "piece", synchro)
    try:
        attendre_pret(synchro, premier)
        second = lancer(depot, "piece")
        try:
            lire_jusqu_a(second.stderr, "attente", second)
            os.killpg(second.pid, signal.SIGTERM)
            assert second.wait(DELAI) == 130
        finally:
            arreter(second)
        assert depot.etat("piece")["etat"] == "en cours"
        assert "construire commence" in depot.log("piece")
        liberer(synchro)
        assert premier.wait(DELAI) == 0
    finally:
        arreter(premier)
    assert depot.etat("piece")["etat"] == "OK"


def test_generer_lot_isole_sys_modules_et_empreintes(depot):
    commun = depot.commun()
    kit = depot.racine / "pieces" / "mon_lot" / "kit.py"
    kit.parent.mkdir(parents=True)
    kit.write_text("from commun.jeux import jeu\nVAL = 20 + jeu('PLA', 'libre')\n", encoding="utf-8")
    source_a = depot.ecrire(
        "mon_lot/a",
        "from build123d import Align, Box\nfrom pieces.mon_lot.kit import VAL\n"
        "def construire():\n    return Box(VAL, 10, 10, align=(Align.CENTER, Align.CENTER, Align.MIN))\n",
    )
    source_b = depot.ecrire(
        "mon_lot/b",
        "from build123d import Align, Box\nfrom pieces.mon_lot.kit import VAL\n"
        "def construire():\n    return Box(VAL + 5, 10, 10, align=(Align.CENTER, Align.CENTER, Align.MIN))\n",
    )
    assert depot.generer("mon_lot") == 0
    for identifiant, source in [("mon_lot/a", source_a), ("mon_lot/b", source_b)]:
        etat = depot.etat(identifiant)
        assert_comme_l_exemple(etat, "ok")
        assert etat["empreintes"][f"pieces/{identifiant}/piece.py"] == sha(source)
        assert etat["empreintes"]["pieces/mon_lot/kit.py"] == sha(kit)
        assert etat["empreintes"]["commun/jeux.py"] == sha(commun / "jeux.py")


@pytest.mark.parametrize("signe", [signal.SIGTERM, signal.SIGINT])
def test_generer_lot_sigterm_meme_pgid_interrompt_en_130(depot, tmp_path, signe):
    depot.ecrire("mon_lot/a", SYNCHRONISEE)
    depot.boite("mon_lot/b")
    synchro = fifos(tmp_path / "synchro")
    run = lancer(depot, "mon_lot", synchro, uv=True)
    try:
        attendre_pret(synchro, run)
        en_cours = depot.etat("mon_lot/a")
        assert en_cours["etat"] == "en cours"
        # Même PGID : le signal envoyé au groupe du lot arrête la sous-pièce et la boucle parente.
        assert en_cours["groupe"] == os.getpgid(run.pid)
        os.killpg(run.pid, signe)
        assert run.wait(DELAI) == 130
    finally:
        _, erreur = arreter(run)
    etat_a = depot.etat("mon_lot/a")
    assert (etat_a["etat"], etat_a["code"]) == ("interrompu", 130)
    assert_comme_l_exemple(etat_a, "interrompu")
    assert "Traceback" not in erreur.decode()
    assert not (depot.out / "mon_lot" / "a.json.tmp").exists()
    assert depot.verrou_libre("mon_lot/a")
    assert not (depot.out / "mon_lot" / "b.json").exists(), "la sous-pièce suivante ne doit pas partir"
