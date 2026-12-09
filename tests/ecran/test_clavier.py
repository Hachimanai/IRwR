"""Interactions de l'Établi : table focus × touche, ordre de tabulation, Arrêter (run de l'appli et
run de terminal), chrono, champ de cote (✓ puis ↻, « modifié ailleurs », saisie refusée,
constantes calculées) et annonces, sur les sorties de référence de `cargo test`."""

import datetime
from typing import Any

import pytest
from banc import AFFICHAGES, ECRITURES, Ecran, atelier, ligne, reponses_par_defaut
from playwright.sync_api import Locator, expect

# Le chrono des runs d'exemple part à 16:30:00 ; l'horloge de la page est figée 16 s plus tard.
MAINTENANT = datetime.datetime.fromisoformat("2026-12-08T16:30:16+01:00")
LUE = ECRITURES["ecrite"]["demande"]["empreinte"]
ECHEC = "rgb(239, 122, 114)"  # --echec
SECONDAIRE = "rgb(163, 167, 173)"  # --secondaire


def piece(cas: str, nom: str | None = None, **champs: Any) -> dict[str, Any]:
    """Une pièce `nom` (sinon `cas`) affichée comme le cas de référence `cas` ; ses cotes sont
    celles de la source d'`exemple` dans `atelier.json` : PAS = 14.0, TOTAL = 2 * PAS."""
    p = atelier(cas)["pieces"][0]
    return {**p, "nom": nom or cas, **champs}


def ouvrir(ecran: Ecran, *pieces: dict[str, Any], bambu: bool = False) -> None:
    """Ouvre l'Établi sur `pieces`, la première affichée, l'horloge figée à `MAINTENANT`."""
    reponses = reponses_par_defaut()
    reponses["atelier"] = {**atelier("ok", bambu=bambu), "pieces": list(pieces)}
    reponses["preferences"] = {"derniere_piece": pieces[0]["nom"], "vues_depliees": False}
    ecran.page.clock.install(time=MAINTENANT)
    ecran.ouvrir(reponses)


def emettre(ecran: Ecran, *pieces: dict[str, Any]) -> None:
    ecran.emettre({**atelier("ok"), "pieces": list(pieces)})


def champ(ecran: Ecran, nom: str = "PAS") -> Locator:
    return ecran.page.get_by_role("textbox", name=nom)


def retour(ecran: Ecran) -> Locator:
    return ecran.page.locator(".retour-cote").first


def focus(ecran: Ecran) -> str:
    """Le contrôle qui a le focus : son id, sinon sa classe, et la pièce d'une ligne de la liste."""
    return ecran.page.evaluate(
        """() => {
      const el = document.activeElement;
      return el.id || [el.className, el.dataset.nom].filter(Boolean).join(" ");
    }"""
    )


# -- Table focus × touche (15A, 17A, 19A, D24) -------------------------------------------------


def _sur_la_liste(ecran: Ecran) -> None:
    ecran.page.get_by_role("button", name="en_cours en cours").focus()


def _sur_generer(ecran: Ecran) -> None:
    ecran.page.get_by_role("button", name="Relancer").focus()


def _sur_arreter(ecran: Ecran) -> None:
    ecran.page.get_by_role("button", name="Arrêter").focus()


def _sur_la_ligne_d_etat(ecran: Ecran) -> None:
    ecran.page.locator("#ligne-etat").focus()


def _champ_intact(ecran: Ecran) -> None:
    champ(ecran).focus()


def _champ_modifie(ecran: Ecran) -> None:
    champ(ecran).fill("15,5")


# Focus, touche, puis les appels attendus et ce qui doit se voir après : (generer, arreter,
# ecrire_cote) et valeur du champ PAS.
TABLE = {
    "liste, Ctrl+Entrée : Générer": (_sur_la_liste, "Control+Enter", (1, 0, 0), "14.0"),
    "Générer, Ctrl+Entrée : un seul Générer": (_sur_generer, "Control+Enter", (1, 0, 0), "14.0"),
    "Arrêter, Ctrl+Entrée : Générer, pas Arrêter": (
        _sur_arreter,
        "Control+Enter",
        (1, 0, 0),
        "14.0",
    ),
    "champ intact, Ctrl+Entrée : Générer": (_champ_intact, "Control+Enter", (1, 0, 0), "14.0"),
    "champ modifié, Ctrl+Entrée : écrit, sans Générer": (
        _champ_modifie,
        "Control+Enter",
        (0, 0, 1),
        "15,5",
    ),
    "champ modifié, Entrée : écrit": (_champ_modifie, "Enter", (0, 0, 1), "15,5"),
    "champ modifié, Échap : remet la valeur du fichier": (
        _champ_modifie,
        "Escape",
        (0, 0, 0),
        "14.0",
    ),
    "ligne d'état, Échap : Arrêter": (_sur_la_ligne_d_etat, "Escape", (0, 1, 0), "14.0"),
    "Arrêter, Échap : Arrêter": (_sur_arreter, "Escape", (0, 1, 0), "14.0"),
    "liste, Échap : rien": (_sur_la_liste, "Escape", (0, 0, 0), "14.0"),
}


@pytest.mark.parametrize("cas", TABLE)
def test_table_focus_touche(ecran: Ecran, cas: str) -> None:
    placer, touche, (generer, arreter, ecrire), valeur = TABLE[cas]
    ouvrir(ecran, piece("en_cours"))
    placer(ecran)
    ecran.page.keyboard.press(touche)
    expect(champ(ecran)).to_have_value(valeur)
    if ecrire:
        expect(retour(ecran)).to_contain_text("✓")
    # Une demande arrivée en retard se verrait au prochain tour de la boucle de la page.
    ecran.page.evaluate("new Promise((fin) => setTimeout(fin, 0))")
    ecran.page.clock.run_for(10)
    assert len(ecran.appels("generer")) == generer
    assert len(ecran.appels("arreter")) == arreter
    assert len(ecran.appels("ecrire_cote")) == ecrire


def test_echap_sans_run_n_est_pas_consomme_par_la_ligne_d_etat(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    page = ecran.page
    page.locator("#ligne-etat").focus()
    consomme = page.evaluate(
        """() => {
      const e = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
      document.activeElement.dispatchEvent(e);
      return e.defaultPrevented;
    }"""
    )
    assert consomme is False
    assert ecran.appels("arreter") == []


def test_echap_dans_un_champ_ne_ferme_pas_la_vue_en_grand(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    page = ecran.page
    page.get_by_role("button", name="vue face").click()
    grand = page.locator(".grand")
    expect(grand).to_be_visible()
    champ(ecran).fill("15")
    page.keyboard.press("Escape")
    expect(champ(ecran)).to_have_value("14.0")
    expect(grand).to_be_visible()
    page.get_by_role("button", name="← 3D").focus()
    page.keyboard.press("Escape")
    expect(grand).to_be_hidden()


def test_les_fleches_passent_d_une_piece_a_l_autre(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"), piece("echec"), piece("jamais"))
    page = ecran.page
    page.get_by_role("button", name="ok OK").focus()
    page.keyboard.press("ArrowDown")
    expect(page.locator("#nom-piece")).to_have_text("echec")
    assert focus(ecran) == "ligne-piece echec"
    page.keyboard.press("ArrowDown")
    page.keyboard.press("ArrowDown")
    expect(page.locator("#nom-piece")).to_have_text("jamais")
    page.keyboard.press("ArrowUp")
    expect(page.locator("#nom-piece")).to_have_text("echec")
    # Une seule pièce de la liste dans l'ordre de tabulation : celle qui est affichée.
    roving = page.locator(".ligne-piece[tabindex='0']")
    assert roving.evaluate_all("(b) => b.map((x) => x.dataset.nom)") == ["echec"]
    assert ecran.appels("noter_preferences")[-1]["preferences"]["derniere_piece"] == "echec"


# -- Ordre de tabulation (15A, q033) -----------------------------------------------------------


def test_l_ordre_de_tabulation_va_de_la_liste_a_l_en_tete(ecran: Ecran) -> None:
    # Un run en cours sur un rendu déjà là : Arrêter et les vues sont dans l'ordre.
    pngs = {"pngs": AFFICHAGES["ok"]["pngs"], "fin": AFFICHAGES["ok"]["fin"]}
    ouvrir(ecran, piece("en_cours", affichage={**AFFICHAGES["en_cours"], **pngs}), piece("ok"))
    page = ecran.page
    page.locator("body").focus()
    vus: list[str] = []
    for _ in range(40):
        page.keyboard.press("Tab")
        vus.append(focus(ecran))
        if vus[-1] == "bambu":
            break
    attendus = [
        "ligne-piece en_cours",
        "nouvelle",
        "ligne-etat",
        "arreter",
        "colonne",
        "plus-de-vues",
        "cote-0",
        "generer",
        "bambu",
    ]
    assert set(attendus) <= set(vus), vus
    rangs = [vus.index(a) for a in attendus]
    assert rangs == sorted(rangs), vus
    assert "ligne-piece ok" not in vus, vus
    # Les vignettes viennent entre « +6 vues » et les cotes.
    vignettes = [i for i, v in enumerate(vus) if v == "ouvrir"]
    assert vignettes and rangs[5] < min(vignettes) and max(vignettes) < rangs[6], vus


def test_bambu_grise_reste_focalisable_et_dit_sa_raison(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"), bambu=False)
    page = ecran.page
    bouton = page.get_by_role("button", name="Bambu Studio")
    expect(bouton).to_have_attribute("aria-disabled", "true")
    expect(bouton).to_be_disabled()
    page.get_by_role("button", name="Générer").focus()
    page.keyboard.press("Tab")
    expect(bouton).to_be_focused()
    expect(bouton).to_have_accessible_description("Bambu Studio introuvable")
    page.keyboard.press("Enter")
    page.keyboard.press("Space")
    emettre(ecran, piece("echec"))
    expect(bouton).to_have_accessible_description("Bambu Studio introuvable")
    assert ecran.appels("ouvrir_bambu") == []


def test_bambu_sans_export_le_dit_et_s_ouvre_des_qu_il_y_en_a_un(ecran: Ecran) -> None:
    ouvrir(ecran, piece("echec"), bambu=True)
    page = ecran.page
    bouton = page.get_by_role("button", name="Bambu Studio")
    expect(bouton).to_have_accessible_description("pas d'export")
    bouton.focus()
    page.keyboard.press("Enter")
    assert ecran.appels("ouvrir_bambu") == []
    ecran.emettre(
        {**atelier("ok", bambu=True), "pieces": [piece("echec", export="exemple/exemple.step")]}
    )
    expect(bouton).to_have_attribute("aria-disabled", "false")
    expect(bouton).to_have_accessible_description("")
    page.keyboard.press("Enter")
    assert ecran.appels("ouvrir_bambu") == [{"nom": "echec"}]


# -- Arrêter et chrono (DT4 : 8A, 9A, D21) ------------------------------------------------------


@pytest.mark.parametrize(
    ("cas", "arrete", "avant"),
    [
        ("en_cours", "arrete", "↻ en cours · 0:16"),
        ("externe", "interrompu", "↻ en cours · terminal · 0:16"),
    ],
    ids=["run de l'appli", "run de terminal"],
)
def test_arreter_donne_interrompu(ecran: Ecran, cas: str, arrete: str, avant: str) -> None:
    ouvrir(ecran, piece(cas, "gachette"))
    page = ecran.page
    assert ligne(ecran) == avant
    page.get_by_role("button", name="Arrêter").click()
    assert ecran.appels("arreter") == [{"nom": "gachette"}]
    emettre(ecran, piece(arrete, "gachette"))
    expect(page.locator("#ligne-etat")).to_have_attribute("data-etat", "interrompu")
    assert ligne(ecran).startswith("■ interrompu")
    expect(page.get_by_role("button", name="Arrêter")).to_be_hidden()


def test_arreter_au_clavier_garde_le_focus_sur_la_ligne_d_etat(ecran: Ecran) -> None:
    ouvrir(ecran, piece("externe", "gachette"))
    page = ecran.page
    page.get_by_role("button", name="Arrêter").focus()
    page.keyboard.press("Enter")
    assert ecran.appels("arreter") == [{"nom": "gachette"}]
    emettre(ecran, piece("interrompu", "gachette"))
    expect(page.locator("#ligne-etat")).to_be_focused()


def secondes(ecran: Ecran) -> int:
    """Le chrono de la ligne d'état, en secondes."""
    minutes, secondes = ecran.page.locator("#ligne-etat .age").inner_text().strip(" ·").split(":")
    return int(minutes) * 60 + int(secondes)


def test_le_chrono_avance_et_repart_sans_clignoter(ecran: Ecran) -> None:
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    page.clock.pause_at(MAINTENANT + datetime.timedelta(seconds=1))
    avant = secondes(ecran)
    assert avant >= 16
    page.clock.run_for(5000)
    assert secondes(ecran) == avant + 5
    # Un run remplacé par un enregistrement reste « en cours » (8A), sans « interrompu ».
    page.evaluate(
        """() => {
      window.etats = [];
      new MutationObserver(() => window.etats.push(
        document.querySelector("#ligne-etat").dataset.etat))
        .observe(document.querySelector("#ligne-etat"), { attributes: true, subtree: true,
                 childList: true, characterData: true });
    }"""
    )
    emettre(ecran, piece("remplace", "en_cours"))
    expect(page.get_by_role("button", name="Arrêter")).to_be_visible()
    # Le run relancé : son chrono repart de zéro.
    maintenant = page.evaluate("new Date().toISOString()")
    relance = {**AFFICHAGES["en_cours"], "chrono": maintenant}
    emettre(ecran, piece("en_cours", affichage=relance))
    assert secondes(ecran) == 0
    page.clock.run_for(2000)
    assert secondes(ecran) == 1
    assert set(page.evaluate("window.etats")) <= {"en cours"}
    assert ligne(ecran) == "↻ en cours · 0:01"


# -- Champ de cote (DT5 : 17A, D11) ------------------------------------------------------------


def test_ecrire_une_cote_donne_une_coche_puis_en_cours(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    demande = ECRITURES["ecrite"]["demande"]
    champ(ecran).fill(demande["saisie"])
    page.keyboard.press("Enter")
    expect(retour(ecran)).to_have_text("✓écrite")
    assert ecran.appels("ecrire_cote") == [demande]
    expect(champ(ecran)).to_be_focused()
    page.clock.run_for(1000)
    expect(retour(ecran)).to_have_text("")
    # La surveillance du cœur relance : l'état vient de l'événement, la cote relue aussi.
    relue = {**piece("en_cours", "exemple")["cotes"], "empreinte": ECRITURES["ecrite"]["retour"]["empreinte"]}
    relue["cotes"] = [{**relue["cotes"][0], "texte": "15.5"}, relue["cotes"][1]]
    emettre(ecran, piece("en_cours", "exemple", cotes=relue))
    assert ligne(ecran).startswith("↻ en cours")
    expect(champ(ecran)).to_have_value("15.5")


def test_la_saisie_suivante_redemande_l_empreinte_ecrite(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    champ(ecran).fill("15,5")
    ecran.page.keyboard.press("Enter")
    expect(retour(ecran)).to_contain_text("✓")
    champ(ecran).fill("16")
    ecran.page.keyboard.press("Enter")
    assert len(ecran.appels("ecrire_cote")) == 2
    assert ecran.appels("ecrire_cote")[1]["empreinte"] == ECRITURES["ecrite"]["retour"]["empreinte"]


def test_entree_puis_sortie_du_champ_n_ecrit_qu_une_fois(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    champ(ecran).fill("15,5")
    ecran.page.keyboard.press("Enter")
    ecran.page.keyboard.press("Tab")
    expect(retour(ecran)).to_contain_text("✓")
    assert len(ecran.appels("ecrire_cote")) == 1


def test_sortir_d_un_champ_modifie_l_ecrit(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    champ(ecran).fill("15,5")
    ecran.page.keyboard.press("Tab")
    assert ecran.appels("ecrire_cote") == [ECRITURES["ecrite"]["demande"]]


def test_une_saisie_en_cours_survit_aux_evenements(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    champ(ecran).fill("15")
    emettre(ecran, piece("en_cours", "exemple"))
    expect(ecran.page.locator("#ligne-etat")).to_have_attribute("data-etat", "en cours")
    expect(champ(ecran)).to_have_value("15")
    expect(champ(ecran)).to_be_focused()


def test_une_valeur_identique_n_ecrit_rien_et_reprend_le_texte_du_fichier(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    ecran.repondre("ecrire_cote", ECRITURES["inchangee"])
    champ(ecran).fill("14")
    ecran.page.keyboard.press("Enter")
    expect(champ(ecran)).to_have_value("14.0")
    expect(retour(ecran)).to_have_text("")
    assert ecran.appels("ecrire_cote") == [ECRITURES["inchangee"]["demande"]]


def test_modifie_ailleurs_relit_le_champ(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.repondre("ecrire_cote", ECRITURES["modifie_ailleurs"])
    champ(ecran).fill("15")
    page.keyboard.press("Enter")
    expect(retour(ecran)).to_have_text(ECRITURES["modifie_ailleurs"]["refus"])
    expect(champ(ecran)).to_have_value("14.0")
    expect(champ(ecran)).not_to_have_attribute("aria-invalid", "true")
    # Le fichier réécrit par Claude arrive avec l'événement : le champ suit.
    relue = {**piece("ok")["cotes"], "empreinte": "f" * 64}
    relue["cotes"] = [{**relue["cotes"][0], "texte": "16.0"}, relue["cotes"][1]]
    emettre(ecran, piece("ok", "exemple", cotes=relue))
    expect(champ(ecran)).to_have_value("16.0")
    # La saisie suivante part du fichier relu.
    ecran.repondre("ecrire_cote", ECRITURES["ecrite"])
    champ(ecran).fill("17")
    page.keyboard.press("Enter")
    assert len(ecran.appels("ecrire_cote")) == 2
    assert ecran.appels("ecrire_cote")[1]["empreinte"] == "f" * 64


def test_une_saisie_invalide_met_le_champ_en_rouge(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    reference = ECRITURES["saisie_invalide"]
    ecran.repondre("ecrire_cote", reference)
    champ(ecran).fill(reference["demande"]["saisie"])
    page.keyboard.press("Enter")
    expect(champ(ecran)).to_have_attribute("aria-invalid", "true")
    expect(champ(ecran)).to_have_css("border-color", ECHEC)
    expect(retour(ecran)).to_have_text(reference["refus"])
    expect(champ(ecran)).to_have_accessible_description(reference["refus"])
    expect(champ(ecran)).to_have_value(reference["demande"]["saisie"])
    assert ecran.appels("ecrire_cote") == [reference["demande"]]
    # La même saisie ne repart pas en quittant le champ ; Échap remet la valeur du fichier.
    page.keyboard.press("Tab")
    champ(ecran).focus()
    page.keyboard.press("Escape")
    expect(champ(ecran)).to_have_value("14.0")
    expect(champ(ecran)).not_to_have_attribute("aria-invalid", "true")
    expect(retour(ecran)).to_have_text("")
    assert len(ecran.appels("ecrire_cote")) == 1


def test_les_constantes_calculees_sont_en_gris_et_non_editables(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    page = ecran.page
    calculee = page.locator(".liste-cotes dd.calculee")
    expect(calculee).to_have_text("2 * PAS")
    expect(calculee).to_have_attribute("title", "2 * PAS")
    expect(calculee).to_have_css("color", SECONDAIRE)
    assert calculee.locator("input").count() == 0
    expect(page.get_by_role("textbox")).to_have_count(1)
    expect(champ(ecran)).to_have_value("14.0")


# -- Annonces (15A) ----------------------------------------------------------------------------


def test_la_ligne_d_etat_s_annonce_avec_le_nom_de_la_piece(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "gachette"))
    page = ecran.page
    annonce = page.locator("#ligne-etat [aria-live='polite']")
    expect(annonce.locator(".nom-annonce")).to_have_text("gachette : ")
    expect(annonce.locator(".symbole")).to_have_attribute("aria-hidden", "true")
    expect(annonce.locator(".mot")).to_have_text("OK")
    emettre(ecran, piece("echec", "gachette"))
    expect(annonce.locator(".mot")).to_have_text("ÉCHEC")
    expect(annonce.locator(".detail")).to_have_text(" · 1 écart")
    # Le chrono et l'âge restent hors de la région annoncée : ils changent chaque seconde.
    emettre(ecran, piece("en_cours", "gachette"))
    assert annonce.locator(".age").count() == 0
    expect(page.locator(".retour-cote")).to_have_attribute("aria-live", "polite")


def test_les_regions_sont_nommees(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    page = ecran.page
    for role, nom in [
        ("navigation", "pièces"),
        ("main", "pièce"),
        ("region", "vues"),
        ("region", "cotes"),
        ("region", "vue 3D"),
    ]:
        expect(page.get_by_role(role, name=nom)).to_have_count(1)
