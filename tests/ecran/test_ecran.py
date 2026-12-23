"""Premier passage du banc d'écran : la page se charge avec le bouchon, sa région nommée se lit,
et `pont.js` reçoit les réponses de référence."""

import re

import pytest
from banc import (
    AFFICHAGES,
    CONFIGURATION,
    PREFERENCES,
    RACINE,
    SORTIE,
    Ecran,
    atelier,
    reponses_par_defaut,
)
from playwright.sync_api import Error, expect

CSP = CONFIGURATION["app"]["security"]["csp"]

PONT = """async () => {
  const debut = window.__BOUCHON__.appels.length;
  const pont = await import("./pont.js");
  const recus = [];
  const arreter = await pont.ecouter("affichage", (payload) => recus.push(payload));
  const atelier = window.__BOUCHON__.reponses.atelier;
  window.__BOUCHON__.emettre("affichage", atelier);
  arreter();
  window.__BOUCHON__.emettre("affichage", { ...atelier, ecartes: [] });
  let refus = null;
  try {
    await pont.invoquer("inconnue");
  } catch (erreur) {
    refus = String(erreur);
  }
  return {
    atelier: await pont.invoquer("atelier"),
    preferences: await pont.invoquer("preferences"),
    noter: await pont.invoquer("noter_preferences", { preferences: { derniere_piece: "ok", vues_depliees: true } }),
    adresse: pont.adresseDeSortie("/depot/out", "ok/face.png"),
    recus,
    refus,
    appels: window.__BOUCHON__.appels.slice(debut).filter((a) => a.commande !== "tracer_ecran"),
  };
}"""


def test_la_page_montre_la_region_piece(ecran: Ecran) -> None:
    reponse = ecran.ouvrir()
    assert reponse is not None
    assert reponse.header_value("content-security-policy") == CSP
    expect(ecran.page.get_by_role("heading", name="Établi")).to_be_visible()
    expect(ecran.page.get_by_role("main", name="pièce")).to_be_attached()


def test_le_pont_recoit_les_reponses_de_reference(ecran: Ecran) -> None:
    reponses = {
        "atelier": atelier("ok", "echec_perime", "echec"),
        "preferences": PREFERENCES["piece_notee"],
        "noter_preferences": None,
        "tracer_ecran": None,
    }
    ecran.ouvrir(reponses)
    vu = ecran.page.evaluate(PONT)
    assert vu["atelier"] == reponses["atelier"]
    assert vu["atelier"]["pieces"][1]["affichage"] == AFFICHAGES["echec_perime"]
    assert vu["preferences"] == {
        "derniere_piece": "echec",
        "vues_depliees": True,
        "hauteur_terminal": 15,
        "terminal_replie": False,
        "lots_deplies": [],
        "mode_lot_3d": "plateau",
    }
    assert vu["preferences"]["derniere_piece"] in [p["nom"] for p in vu["atelier"]["pieces"]]
    assert vu["noter"] is None
    assert vu["adresse"] == "http://asset.localhost/" + f"{SORTIE}/ok/face.png".replace("/", "%2F")
    assert vu["recus"] == [reponses["atelier"]]
    assert vu["refus"] == "Command inconnue not found"
    assert [appel["commande"] for appel in vu["appels"]] == [
        "inconnue",
        "atelier",
        "preferences",
        "noter_preferences",
    ]
    assert vu["appels"][3]["arguments"] == {
        "preferences": {"derniere_piece": "ok", "vues_depliees": True}
    }


def test_une_requete_distante_est_arretee_et_relevee(ecran: Ecran) -> None:
    ecran.ouvrir()
    with pytest.raises(Error):
        ecran.page.goto("https://exemple.invalid/fuite")
    assert ecran.distantes == ["https://exemple.invalid/fuite"]
    with pytest.raises(pytest.fail.Exception, match="origine distante"):
        ecran.relever()
    ecran.distantes.clear()


def test_une_erreur_de_la_page_fait_echouer_le_test(ecran: Ecran) -> None:
    ecran.ouvrir()
    ecran.page.evaluate("setTimeout(() => { throw new Error('cassé exprès'); })")
    ecran.page.wait_for_function("new Promise((fin) => setTimeout(() => fin(true), 50))")
    assert any("cassé exprès" in erreur for erreur in ecran.erreurs)
    with pytest.raises(pytest.fail.Exception, match="erreurs de la page"):
        ecran.relever()
    ecran.erreurs.clear()


def test_le_bouchon_repond_aux_commandes_declarees_et_a_elles_seules() -> None:
    build = (RACINE / "ide" / "build.rs").read_text(encoding="utf-8")
    liste = build[build.index("const COMMANDES") :]
    declarees = set(re.findall(r'"([a-z_]+)"', liste[: liste.index("];")]))
    assert set(reponses_par_defaut()) == declarees
    # L'écran n'invoque que des commandes déclarées, toutes rendues par le bouchon.
    ecran = "".join(f.read_text(encoding="utf-8") for f in (RACINE / "ide" / "ui").glob("*.js"))
    invoquees = set(re.findall(r'invoquer\("([a-z_]+)"', ecran))
    assert invoquees and invoquees <= declarees, invoquees - declarees
