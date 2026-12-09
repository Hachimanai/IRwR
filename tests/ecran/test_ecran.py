"""Premier passage du banc d'écran : la page se charge avec le bouchon, sa région nommée se lit,
et `pont.js` reçoit les réponses de référence."""

import pytest
from banc import AFFICHAGES, CONFIGURATION, PREFERENCES, SORTIE, Ecran, atelier
from playwright.sync_api import Error, expect

CSP = CONFIGURATION["app"]["security"]["csp"]

PONT = """async () => {
  const pont = await import("./pont.js");
  const recus = [];
  const arreter = await pont.ecouter("affichage", (payload) => recus.push(payload));
  window.__BOUCHON__.emettre("affichage", { vu: 1 });
  arreter();
  window.__BOUCHON__.emettre("affichage", { vu: 2 });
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
    appels: window.__BOUCHON__.appels,
  };
}"""


def test_la_page_montre_la_region_piece(ecran: Ecran) -> None:
    reponse = ecran.ouvrir()
    assert reponse is not None
    assert reponse.header_value("content-security-policy") == CSP
    expect(ecran.page.get_by_role("heading", name="Établi")).to_be_visible()
    expect(ecran.page.get_by_role("main", name="pièce")).to_be_attached()
    assert ecran.erreurs == []


def test_le_pont_recoit_les_reponses_de_reference(ecran: Ecran) -> None:
    reponses = {
        "atelier": atelier("ok", "echec_perime"),
        "preferences": PREFERENCES["exemple_deplie"],
        "noter_preferences": None,
    }
    ecran.ouvrir(reponses)
    vu = ecran.page.evaluate(PONT)
    assert vu["atelier"] == reponses["atelier"]
    assert vu["atelier"]["pieces"][1]["affichage"] == AFFICHAGES["echec_perime"]
    assert vu["preferences"] == {"derniere_piece": "exemple", "vues_depliees": True}
    assert vu["noter"] is None
    assert vu["adresse"] == "asset://localhost/" + f"{SORTIE}/ok/face.png".replace("/", "%2F")
    assert vu["recus"] == [{"vu": 1}]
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
    assert ecran.erreurs == []


def test_une_requete_distante_est_arretee_et_relevee(ecran: Ecran) -> None:
    ecran.ouvrir()
    with pytest.raises(Error):
        ecran.page.goto("https://exemple.invalid/fuite")
    assert ecran.distantes == ["https://exemple.invalid/fuite"]
    ecran.distantes.clear()
