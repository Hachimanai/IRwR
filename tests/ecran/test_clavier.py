"""Interactions de l'Établi : table focus × touche, ordre de tabulation, Arrêter, chrono, champ de
cote et annonces, sur les sorties de référence de `cargo test`."""

import datetime
import re
import time
from typing import Any

import pytest
import banc
from banc import AFFICHAGES, ECRITURES, TERMINAUX, Ecran, atelier, emettre, ligne, piece
from playwright.sync_api import Locator, expect

# Le chrono des runs d'exemple part à 16:30:00 ; l'horloge de la page est figée 16 s plus tard.
MAINTENANT = datetime.datetime.fromisoformat("2026-12-08T16:30:16+01:00")
LUE = ECRITURES["ecrite"]["demande"]["empreinte"]
ECHEC = "rgb(239, 122, 114)"  # --echec
SECONDAIRE = "rgb(163, 167, 173)"  # --secondaire
TEXTE = "rgb(230, 227, 220)"  # --texte
ACTION = "rgb(240, 166, 74)"  # --action


def ouvrir(ecran: Ecran, *pieces: dict[str, Any], bambu: bool = False) -> None:
    """Ouvre l'Établi sur `pieces`, la première affichée, l'horloge arrêtée à `MAINTENANT` :
    elle n'avance que par `clock.run_for`."""
    ecran.page.clock.install(time=MAINTENANT - datetime.timedelta(minutes=1))
    ecran.page.clock.pause_at(MAINTENANT)
    banc.ouvrir(ecran, *pieces, bambu=bambu)


def champ(ecran: Ecran, nom: str = "PAS") -> Locator:
    return ecran.page.get_by_role("textbox", name=nom)


def retour(ecran: Ecran) -> Locator:
    return ecran.page.locator(".retour-cote").first


def attendre_appels(ecran: Ecran, commande: str, n: int) -> None:
    """Attend que la page ait fait `n` appels de `commande` ; l'horloge arrêtée de la page ne
    sert pas à attendre."""
    fin = time.monotonic() + 5
    while len(ecran.appels(commande)) < n:
        assert time.monotonic() < fin, ecran.appels(commande)
        time.sleep(0.02)


def focus(ecran: Ecran) -> str:
    """Le contrôle qui a le focus : son id, sinon sa classe, et la pièce d'une ligne de la liste."""
    return ecran.page.evaluate(
        """() => {
      const el = document.activeElement;
      return el.id || [el.className, el.dataset.nom].filter(Boolean).join(" ");
    }"""
    )


# -- Table focus × touche -------------------------------------------------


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


def saisie(ecran: Ecran, nom: str = "en_cours") -> Locator:
    """La zone de saisie de l'xterm de `nom`, celle qui prend le focus du terminal."""
    return ecran.page.locator(f'.ecran-terminal[data-nom="{nom}"] textarea')


def _dans_le_terminal(ecran: Ecran, cas: str = "en_cours") -> None:
    """Ouvre au clic le terminal de la pièce affichée `en_cours`, montrée comme `cas`, où tourne
    agy : le focus est à l'xterm."""
    ecran.page.get_by_role("button", name="Ouvrir le terminal de en_cours").click()
    emettre(ecran, piece(cas, "en_cours", terminal=TERMINAUX["agy"]))
    expect(saisie(ecran)).to_be_focused()


def _liste_et_terminal_vivant(ecran: Ecran) -> None:
    _dans_le_terminal(ecran)
    _sur_la_liste(ecran)


def _au_programme(ecran: Ecran, frappes: int) -> None:
    """La touche est restée au terminal : focus dans l'xterm, et une frappe de plus au programme."""
    expect(saisie(ecran)).to_be_focused()
    attendre_appels(ecran, "terminal_ecrire", frappes + 1)


def _rien_au_programme(ecran: Ecran, frappes: int) -> None:
    ecran.page.wait_for_timeout(200)
    assert len(ecran.appels("terminal_ecrire")) == frappes


def _a_la_liste(ecran: Ecran, frappes: int) -> None:
    expect(ecran.page.locator('.ligne-piece[data-nom="en_cours"]')).to_be_focused()
    _rien_au_programme(ecran, frappes)


def _au_bouton_d_ouverture(ecran: Ecran, _frappes: int) -> None:
    expect(ecran.page.get_by_role("button", name="Ouvrir le terminal de en_cours")).to_be_focused()


def _au_terminal(ecran: Ecran, frappes: int) -> None:
    expect(saisie(ecran)).to_be_focused()
    _rien_au_programme(ecran, frappes)


# Focus, touche, puis les appels attendus et ce qui doit se voir après : (generer, arreter,
# ecrire_cote), valeur du champ PAS, et pour le terminal, où est le focus et ce qu'a reçu le
# programme (vrai xterm.js, faux terminal du bouchon).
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
    "terminal, F6 : la liste, rien au programme": (
        _dans_le_terminal,
        "F6",
        (0, 0, 0),
        "14.0",
        _a_la_liste,
    ),
    "liste, F6 : le terminal vivant": (
        _liste_et_terminal_vivant,
        "F6",
        (0, 0, 0),
        "14.0",
        _au_terminal,
    ),
    "liste, F6 sans terminal : son bouton d'ouverture": (
        _sur_la_liste,
        "F6",
        (0, 0, 0),
        "14.0",
        _au_bouton_d_ouverture,
    ),
    "champ, F6 : le terminal vivant": (
        lambda ecran: (_dans_le_terminal(ecran), _champ_intact(ecran)),
        "F6",
        (0, 0, 0),
        "14.0",
        _au_terminal,
    ),
    "terminal, Tab : au programme": (_dans_le_terminal, "Tab", (0, 0, 0), "14.0", _au_programme),
    "terminal, Échap : au programme, pas Arrêter": (
        _dans_le_terminal,
        "Escape",
        (0, 0, 0),
        "14.0",
        _au_programme,
    ),
    "terminal, ↑ : au programme": (_dans_le_terminal, "ArrowUp", (0, 0, 0), "14.0", _au_programme),
    "terminal, ↓ : au programme": (
        _dans_le_terminal,
        "ArrowDown",
        (0, 0, 0),
        "14.0",
        _au_programme,
    ),
    "terminal, Ctrl+Entrée : au programme, pas Générer": (
        _dans_le_terminal,
        "Control+Enter",
        (0, 0, 0),
        "14.0",
        _au_programme,
    ),
}


@pytest.mark.parametrize("cas", TABLE)
def test_table_focus_touche(ecran: Ecran, cas: str) -> None:
    placer, touche, (generer, arreter, ecrire), valeur, *apres = TABLE[cas]
    ouvrir(ecran, piece("en_cours"))
    placer(ecran)
    frappes = len(ecran.appels("terminal_ecrire"))
    ecran.page.keyboard.press(touche)
    for verifier in apres:
        verifier(ecran, frappes)
    expect(champ(ecran)).to_have_value(valeur)
    if ecrire:
        expect(retour(ecran)).to_contain_text("✓")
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
    page.clock.run_for(300)
    assert ecran.appels("noter_preferences")[-1]["preferences"]["derniere_piece"] == "echec"


def test_une_fleche_tenue_ne_note_que_la_derniere_piece(ecran: Ecran) -> None:
    cas = ["ok", "echec", "jamais", "en_cours", "perime", "interrompu"]
    ouvrir(ecran, *(piece(c) for c in cas))
    page = ecran.page
    page.get_by_role("button", name="ok OK").focus()
    avant = len(ecran.appels("noter_preferences"))
    for _ in range(5):
        page.keyboard.press("ArrowDown")
    expect(page.locator("#nom-piece")).to_have_text("interrompu")
    page.clock.run_for(299)
    assert len(ecran.appels("noter_preferences")) == avant
    page.clock.run_for(1)
    notes = ecran.appels("noter_preferences")[avant:]
    assert [n["preferences"]["derniere_piece"] for n in notes] == ["interrompu"]


# -- Ordre de tabulation -----------------------------------------------------------


def test_l_ordre_de_tabulation_va_de_la_liste_a_l_en_tete(ecran: Ecran) -> None:
    # Un run en cours sur un rendu déjà là : Arrêter et les vues sont dans l'ordre.
    pngs = {"pngs": AFFICHAGES["ok"]["pngs"], "jeton": AFFICHAGES["ok"]["jeton"]}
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


def test_la_raison_de_bambu_grise_se_lit_au_focus_clavier(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"), bambu=False)
    page = ecran.page
    raison = page.locator("#raison-bambu")
    expect(raison).to_be_hidden()
    boutons = page.locator(".entete .bouton")
    avant = [boutons.nth(i).bounding_box() for i in range(2)]
    page.get_by_role("button", name="Générer").focus()
    page.keyboard.press("Tab")
    expect(raison).to_be_visible()
    # La raison s'affiche sous le bouton, sans pousser les boutons de l'en-tête.
    assert [boutons.nth(i).bounding_box() for i in range(2)] == avant
    expect(raison).to_have_text("Bambu Studio introuvable")
    expect(raison).to_have_css("color", SECONDAIRE)
    page.keyboard.press("Shift+Tab")
    expect(raison).to_be_hidden()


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


# -- Arrêter et chrono -------------------------------------------------------------------------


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
    assert secondes(ecran) == 16
    page.clock.run_for(5000)
    assert secondes(ecran) == 21
    expect(page.locator("#ligne-etat .age")).to_have_class("age chiffres")
    expect(page.locator("#ligne-etat .age")).to_have_css("font-family", re.compile("JetBrains Mono"))
    # Un run remplacé par un enregistrement reste « en cours », sans « interrompu ».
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
    page.clock.run_for(1000)
    assert secondes(ecran) == 1
    assert set(page.evaluate("window.etats")) <= {"en cours"}
    assert ligne(ecran) == "↻ en cours · 0:01"


# -- Champ de cote -----------------------------------------------------------------------------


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
    # Le fichier réécrit par agy arrive avec l'événement : le champ suit.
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


# -- Annonces ----------------------------------------------------------------------------


def test_la_ligne_d_etat_s_annonce_avec_le_nom_de_la_piece(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "gachette"))
    page = ecran.page
    annonce = page.locator("#ligne-etat [aria-live='polite']")
    expect(annonce).to_have_attribute("aria-atomic", "true")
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


def test_un_refus_se_dit_au_lecteur_d_ecran(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    expect(ecran.page.locator("#refus")).to_have_attribute("role", "alert")


def test_l_en_tete_reste_en_haut_de_l_ecran(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    page = ecran.page
    entete = page.locator(".entete").bounding_box()
    etabli = page.locator(".etabli").bounding_box()
    assert entete and etabli and entete["y"] == 0 and entete["y"] + entete["height"] <= etabli["y"]


# -- Champ de cote : écritures en vol et saisies refusées ----------------------------------------

ECRITE = ECRITURES["ecrite"]["retour"]["empreinte"]


def lecture(*cotes: tuple[str, int, str, bool], empreinte: str = LUE) -> dict[str, Any]:
    """Cotes reçues du cœur : (nom, ligne, texte, littérale) par constante."""
    return {
        "fichier": "piece.py",
        "empreinte": empreinte,
        "cotes": [{"nom": n, "ligne": l, "texte": x, "litterale": e} for n, l, x, e in cotes],
    }


def test_entree_puis_sortie_pendant_l_ecriture_n_ecrit_qu_une_fois(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("15,5")
    ecran.page.keyboard.press("Enter")
    ecran.page.keyboard.press("Tab")
    ecran.relacher()
    expect(retour(ecran)).to_have_text("✓écrite")
    assert len(ecran.appels("ecrire_cote")) == 1


def test_echap_pendant_l_ecriture_ne_reecrit_pas_l_ancienne_valeur(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("15,5")
    page.keyboard.press("Enter")
    page.keyboard.press("Escape")
    expect(champ(ecran)).to_have_value("14.0")
    ecran.relacher()
    expect(retour(ecran)).to_have_text("✓écrite")
    page.keyboard.press("Tab")
    assert len(ecran.appels("ecrire_cote")) == 1
    # L'événement qui suit l'écriture montre la valeur du fichier.
    relue = lecture(("PAS", 1, "15.5", True), ("TOTAL", 2, "2 * PAS", False), empreinte=ECRITE)
    emettre(ecran, piece("en_cours", "exemple", cotes=relue))
    expect(champ(ecran)).to_have_value("15.5")


def test_une_frappe_pendant_l_ecriture_repart_du_fichier_ecrit(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("15,5")
    page.keyboard.press("Enter")
    champ(ecran).fill("16")
    page.keyboard.press("Tab")
    assert len(ecran.appels("ecrire_cote")) == 1
    ecran.relacher()
    # Le champ quitté pendant l'écriture : sa nouvelle saisie part dès la réponse.
    attendre_appels(ecran, "ecrire_cote", 2)
    assert ecran.appels("ecrire_cote")[1] == {
        **ECRITURES["ecrite"]["demande"],
        "saisie": "16",
        "empreinte": ECRITE,
    }


def test_un_refus_apres_un_changement_de_piece_se_voit(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"), piece("echec"))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    reference = ECRITURES["saisie_invalide"]
    ecran.repondre("ecrire_cote", reference)
    champ(ecran).fill(reference["demande"]["saisie"])
    page.get_by_role("button", name="echec ÉCHEC").click()
    expect(page.locator("#nom-piece")).to_have_text("echec")
    ecran.relacher()
    expect(page.locator("#refus")).to_have_text(f"✗ exemple, cote PAS : {reference['refus']}")


def test_une_saisie_refusee_repart_quand_on_la_redemande(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    reference = ECRITURES["saisie_invalide"]
    ecran.repondre("ecrire_cote", reference)
    saisie = reference["demande"]["saisie"]
    champ(ecran).fill(saisie)
    page.keyboard.press("Enter")
    expect(champ(ecran)).to_have_attribute("aria-invalid", "true")
    # Retapée après Échap : elle repart, et le refus se redit.
    page.keyboard.press("Escape")
    champ(ecran).fill(saisie)
    expect(retour(ecran)).to_have_text("")
    page.keyboard.press("Enter")
    expect(retour(ecran)).to_have_text(reference["refus"])
    assert len(ecran.appels("ecrire_cote")) == 2
    # Entrée la renvoie telle quelle (cause passagère réparée) ; la sortie du champ, non.
    page.keyboard.press("Enter")
    page.keyboard.press("Tab")
    expect(champ(ecran)).to_have_attribute("aria-invalid", "true")
    assert len(ecran.appels("ecrire_cote")) == 3


def test_l_ecriture_d_un_champ_recale_la_saisie_refusee_d_un_autre(ecran: Ecran) -> None:
    cotes = lecture(("PAS", 1, "14.0", True), ("TOTAL", 2, "2 * PAS", False), ("JEU", 3, "0.2", True))
    ouvrir(ecran, piece("ok", "exemple", cotes=cotes))
    page = ecran.page
    ecran.repondre("ecrire_cote", ECRITURES["saisie_invalide"])
    champ(ecran, "PAS").fill("abc")
    page.keyboard.press("Enter")
    expect(champ(ecran, "PAS")).to_have_attribute("aria-invalid", "true")
    ecran.repondre("ecrire_cote", ECRITURES["ecrite"])
    champ(ecran, "JEU").fill("0,3")
    page.keyboard.press("Enter")
    expect(page.locator(".retour-cote").nth(1)).to_have_text("✓écrite")
    champ(ecran, "PAS").fill("15")
    page.keyboard.press("Enter")
    appels = ecran.appels("ecrire_cote")
    assert [a["empreinte"] for a in appels] == [LUE, LUE, ECRITE]
    assert appels[2]["constante"] == "PAS"


def test_une_saisie_survit_aux_lignes_decalees(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    champ(ecran).fill("15")
    # Une ligne ajoutée en tête par une autre écriture : la liste se refait.
    decalee = lecture(("PAS", 2, "14.0", True), ("TOTAL", 3, "2 * PAS", False), empreinte="e" * 64)
    emettre(ecran, piece("ok", "exemple", cotes=decalee))
    expect(champ(ecran)).to_have_value("15")
    expect(champ(ecran)).to_be_focused()
    expect(champ(ecran)).to_have_css("border-color", SECONDAIRE)
    page.keyboard.press("Enter")
    # Partie de la lecture d'avant, elle est refusée par le cœur, « modifié ailleurs ».
    appels = ecran.appels("ecrire_cote")
    assert [(a["ligne"], a["empreinte"], a["saisie"]) for a in appels] == [(2, LUE, "15")]


def test_un_refus_dans_la_seconde_du_coche_reste_affiche(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    champ(ecran).fill("15,5")
    page.keyboard.press("Enter")
    expect(retour(ecran)).to_have_text("✓écrite")
    reference = ECRITURES["saisie_invalide"]
    ecran.repondre("ecrire_cote", reference)
    champ(ecran).fill(reference["demande"]["saisie"])
    page.keyboard.press("Enter")
    expect(retour(ecran)).to_have_text(reference["refus"])
    page.clock.run_for(1500)
    expect(retour(ecran)).to_have_text(reference["refus"])


def test_ctrl_entree_tenue_ne_relance_pas(ecran: Ecran) -> None:
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    page.get_by_role("button", name="Relancer").focus()
    page.evaluate(
        """() => document.activeElement.dispatchEvent(new KeyboardEvent("keydown",
      { key: "Enter", ctrlKey: true, repeat: true, bubbles: true, cancelable: true }))"""
    )
    assert ecran.appels("generer") == []


def test_ctrl_entree_dans_un_champ_ramene_a_la_valeur_du_fichier_genere(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    champ(ecran).fill("15")
    champ(ecran).fill("14.0")
    ecran.page.keyboard.press("Control+Enter")
    assert ecran.appels("generer") == [{"nom": "ok"}]
    assert ecran.appels("ecrire_cote") == []


def test_le_champ_garde_sa_largeur_quand_un_refus_s_affiche(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1100, "height": 480})
    long = lecture(("EPAISSEUR_AILE_EMPLANTURE", 1, "3.0", True))
    ouvrir(ecran, piece("ok", "exemple", cotes=long))
    page = ecran.page
    zone = champ(ecran, "EPAISSEUR_AILE_EMPLANTURE")
    avant = zone.bounding_box()
    # Le ✓ se pose à droite du champ, même avec un nom long.
    zone.fill("3,5")
    page.keyboard.press("Enter")
    expect(retour(ecran)).to_have_text("✓écrite")
    coche = retour(ecran).bounding_box()
    assert avant and coche and coche["x"] >= avant["x"] + avant["width"]
    assert coche["y"] < avant["y"] + avant["height"]
    reference = ECRITURES["saisie_invalide"]
    ecran.repondre("ecrire_cote", reference)
    zone.fill(reference["demande"]["saisie"])
    page.keyboard.press("Enter")
    expect(retour(ecran)).to_have_text(reference["refus"])
    apres = zone.bounding_box()
    assert avant and apres and apres["width"] == avant["width"]
    colonne = page.locator(".colonne").bounding_box()
    message = retour(ecran).bounding_box()
    assert colonne and message and message["x"] + message["width"] <= colonne["x"] + colonne["width"]


def test_l_anneau_de_la_colonne_reste_dans_sa_case(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1100, "height": 480})
    ouvrir(ecran, piece("ok"))
    page = ecran.page
    colonne = page.get_by_role("complementary", name="vues et cotes")
    colonne.focus()
    anneau = page.evaluate(
        """() => {
      const s = getComputedStyle(document.querySelector(".colonne"));
      return parseFloat(s.outlineWidth) + parseFloat(s.outlineOffset);
    }"""
    )
    boite = colonne.bounding_box()
    piece_ = page.get_by_role("main", name="pièce").bounding_box()
    assert anneau == 4 and boite and piece_
    assert boite["x"] - anneau >= piece_["x"] + piece_["width"]
    assert boite["x"] + boite["width"] + anneau <= 1100
    assert boite["y"] + boite["height"] + anneau <= 480


def test_cliquer_generer_apres_une_saisie_ne_lance_qu_un_run(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    champ(ecran).fill("15,5")
    page.get_by_role("button", name="Générer").click()
    # La sortie du champ écrit la cote ; l'écriture relance le rendu, sans Générer en plus.
    assert ecran.appels("ecrire_cote") == [ECRITURES["ecrite"]["demande"]]
    assert ecran.appels("generer") == []
    page.get_by_role("button", name="Générer").click()
    assert ecran.appels("generer") == [{"nom": "exemple"}]


def test_cliquer_generer_depuis_une_saisie_refusee_genere(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.repondre("ecrire_cote", ECRITURES["saisie_invalide"])
    zone = champ(ecran)
    zone.fill("15,5,0")
    zone.press("Enter")
    expect(zone).to_have_attribute("aria-invalid", "true")
    # La saisie rouge ne repart pas à la sortie du champ : le clic génère la pièce telle quelle.
    page.get_by_role("button", name="Générer").click()
    assert len(ecran.appels("ecrire_cote")) == 1
    assert ecran.appels("generer") == [{"nom": "exemple"}]


def test_cliquer_generer_sur_une_cote_inchangee_genere(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.repondre("ecrire_cote", ECRITURES["inchangee"])
    champ(ecran).fill("14")
    page.get_by_role("button", name="Générer").click()
    # Rien écrit, aucun rendu relancé par la surveillance : le clic génère.
    attendre_appels(ecran, "generer", 1)
    assert len(ecran.appels("ecrire_cote")) == 1
    assert ecran.appels("generer") == [{"nom": "exemple"}]


def test_ctrl_entree_sur_une_cote_inchangee_genere(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    ecran.repondre("ecrire_cote", ECRITURES["inchangee"])
    champ(ecran).fill("14")
    ecran.page.keyboard.press("Control+Enter")
    attendre_appels(ecran, "generer", 1)
    assert ecran.appels("generer") == [{"nom": "exemple"}]


def test_ctrl_entree_pendant_l_ecriture_attend_sa_reponse(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("15,5")
    page.keyboard.press("Enter")
    page.keyboard.press("Control+Enter")
    assert ecran.appels("generer") == []
    ecran.relacher()
    expect(retour(ecran)).to_have_text("✓écrite")
    # Écrite : la surveillance relance le rendu, Ctrl+Entrée n'en ajoute pas.
    assert len(ecran.appels("ecrire_cote")) == 1
    assert ecran.appels("generer") == []


def test_un_double_clic_sur_generer_ne_lance_qu_un_run(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    ecran.page.get_by_role("button", name="Générer").dblclick()
    assert ecran.appels("generer") == [{"nom": "exemple"}]


def test_deux_cotes_ecrites_coup_sur_coup_partent_l_une_apres_l_autre(ecran: Ecran) -> None:
    cotes = lecture(("PAS", 1, "14.0", True), ("TOTAL", 2, "2 * PAS", False), ("JEU", 3, "0.2", True))
    ouvrir(ecran, piece("ok", "exemple", cotes=cotes))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran, "PAS").fill("15,5")
    champ(ecran, "JEU").focus()
    champ(ecran, "JEU").fill("0,3")
    page.keyboard.press("Enter")
    # La seconde attend la première, puis part sur l'empreinte qu'elle a écrite.
    assert len(ecran.appels("ecrire_cote")) == 1
    ecran.relacher()
    attendre_appels(ecran, "ecrire_cote", 2)
    appels = ecran.appels("ecrire_cote")
    assert [(a["constante"], a["empreinte"]) for a in appels] == [("PAS", LUE), ("JEU", ECRITE)]
    ecran.relacher()
    expect(page.locator(".retour-cote").nth(1)).to_have_text("✓écrite")


def test_un_evenement_pendant_l_ecriture_garde_la_saisie(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    reference = ECRITURES["saisie_invalide"]
    ecran.repondre("ecrire_cote", reference)
    ecran.retenir("ecrire_cote")
    champ(ecran).fill(reference["demande"]["saisie"])
    page.keyboard.press("Enter")
    emettre(ecran, piece("ok", "exemple"))
    expect(champ(ecran)).to_have_value(reference["demande"]["saisie"])
    ecran.relacher()
    expect(champ(ecran)).to_have_attribute("aria-invalid", "true")
    expect(retour(ecran)).to_have_text(reference["refus"])
    expect(champ(ecran)).to_have_css("color", TEXTE)


def test_une_saisie_refusee_garde_sa_raison_quand_la_liste_se_refait(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    reference = ECRITURES["saisie_invalide"]
    ecran.repondre("ecrire_cote", reference)
    champ(ecran).fill(reference["demande"]["saisie"])
    ecran.page.keyboard.press("Enter")
    expect(retour(ecran)).to_have_text(reference["refus"])
    decalee = lecture(("PAS", 2, "14.0", True), ("TOTAL", 3, "2 * PAS", False), empreinte="e" * 64)
    emettre(ecran, piece("ok", "exemple", cotes=decalee))
    expect(champ(ecran)).to_have_attribute("aria-invalid", "true")
    expect(retour(ecran)).to_have_text(reference["refus"])


def test_entree_sur_une_saisie_reprise_pendant_l_ecriture_la_renvoie(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("15,5")
    page.keyboard.press("Enter")
    champ(ecran).fill("16")
    page.keyboard.press("Enter")
    ecran.relacher()
    attendre_appels(ecran, "ecrire_cote", 2)
    appels = ecran.appels("ecrire_cote")
    assert [(a["saisie"], a["empreinte"]) for a in appels] == [("15,5", LUE), ("16", ECRITE)]
    expect(champ(ecran)).to_be_focused()


def test_la_ligne_d_etat_garde_sa_hauteur_quand_un_run_commence(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    zone = page.locator("#zone-3d")
    avant = zone.bounding_box()
    expect(page.get_by_role("button", name="Arrêter")).to_be_hidden()
    emettre(ecran, piece("en_cours", "exemple"))
    expect(page.get_by_role("button", name="Arrêter")).to_be_visible()
    assert zone.bounding_box() == avant


def test_arreter_ne_bouge_pas_a_la_dixieme_minute(ecran: Ecran) -> None:
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    arreter = page.get_by_role("button", name="Arrêter")
    page.clock.run_for((9 * 60 + 43) * 1000)
    expect(page.locator("#ligne-etat .age")).to_have_text(re.compile(r"· 9:59$"))
    avant = arreter.bounding_box()
    page.clock.run_for(1000)
    expect(page.locator("#ligne-etat .age")).to_have_text(re.compile(r"· 10:00$"))
    assert arreter.bounding_box() == avant


def test_une_saisie_tapee_pendant_l_ecriture_part_apres_une_liste_refaite(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("15,5")
    page.keyboard.press("Enter")
    champ(ecran).fill("16")
    page.get_by_role("main", name="pièce").locator("#ligne-etat").focus()
    decalee = lecture(("PAS", 2, "14.0", True), ("TOTAL", 3, "2 * PAS", False), empreinte="e" * 64)
    emettre(ecran, piece("ok", "exemple", cotes=decalee))
    expect(champ(ecran)).to_have_value("16")
    ecran.relacher()
    attendre_appels(ecran, "ecrire_cote", 2)
    appels = ecran.appels("ecrire_cote")
    assert [(a["saisie"], a["ligne"], a["empreinte"]) for a in appels] == [("15,5", 1, LUE), ("16", 2, ECRITE)]


def test_un_champ_atteint_au_clavier_garde_son_anneau_dans_la_colonne(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1100, "height": 480})
    nombreuses = lecture(*[(f"C{i:02d}", i, f"{i}.0", i % 4 != 3) for i in range(1, 19)])
    ouvrir(ecran, piece("ok", "exemple", cotes=nombreuses))
    page = ecran.page
    page.get_by_role("button", name="+6 vues").click()
    page.locator(".colonne").focus()
    colonne = page.locator(".colonne").bounding_box()
    assert colonne
    # Aller jusqu'au dernier champ, puis revenir jusqu'aux vignettes du haut.
    for touche in ["Tab"] * 24 + ["Shift+Tab"] * 24:
        page.keyboard.press(touche)
        if not page.evaluate("document.activeElement.parentElement?.closest('.colonne') != null"):
            continue
        boite = page.locator(":focus").bounding_box()
        assert boite and boite["y"] - 4 >= colonne["y"] - 0.5
        assert boite["y"] + boite["height"] + 4 <= colonne["y"] + colonne["height"] + 0.5


def test_une_cote_ramenee_a_sa_valeur_d_avant_s_ecrit_encore(ecran: Ecran) -> None:
    cotes = lecture(("PAS", 1, "14.0", True), ("TOTAL", 2, "2 * PAS", False), ("JEU", 3, "0.2", True))
    ouvrir(ecran, piece("ok", "exemple", cotes=cotes))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran, "PAS").fill("15,5")
    page.keyboard.press("Enter")
    champ(ecran, "JEU").fill("0,3")
    page.keyboard.press("Enter")
    ecran.relacher()
    attendre_appels(ecran, "ecrire_cote", 2)
    # La seconde écriture ramène le fichier à son contenu d'avant : même empreinte qu'au départ.
    ecran.repondre("ecrire_cote", {"retour": {"ecriture": "écrite", "empreinte": LUE}})
    ecran.relacher()
    expect(page.locator(".retour-cote").nth(1)).to_have_text("✓écrite")
    champ(ecran, "PAS").fill("16")
    page.keyboard.press("Enter")
    attendre_appels(ecran, "ecrire_cote", 3)
    assert [a["empreinte"] for a in ecran.appels("ecrire_cote")] == [LUE, ECRITE, LUE]


def test_ctrl_entree_sur_une_saisie_reprise_pendant_l_ecriture_l_ecrit(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("15,5")
    page.keyboard.press("Enter")
    champ(ecran).fill("16")
    page.keyboard.press("Control+Enter")
    ecran.relacher()
    attendre_appels(ecran, "ecrire_cote", 2)
    assert [a["saisie"] for a in ecran.appels("ecrire_cote")] == ["15,5", "16"]
    expect(champ(ecran)).to_be_focused()


def test_le_chrono_garde_l_espace_avant_le_point(ecran: Ecran) -> None:
    ouvrir(ecran, piece("en_cours"))
    ecart = ecran.page.evaluate(
        """() => {
      const age = document.querySelector("#ligne-etat .age");
      const plage = document.createRange();
      plage.setStart(age.firstChild, 1);
      plage.setEnd(age.firstChild, 2);
      return plage.getBoundingClientRect().left - age.getBoundingClientRect().left;
    }"""
    )
    assert ecart >= 2


def test_cliquer_generer_pendant_l_ecriture_du_champ_attend_sa_reponse(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("15,5")
    page.keyboard.press("Enter")
    page.get_by_role("button", name="Générer").click()
    assert ecran.appels("generer") == []
    ecran.relacher()
    expect(retour(ecran)).to_have_text("✓écrite")
    assert ecran.appels("generer") == []


def test_une_cote_inchangee_genere_sa_piece_meme_apres_un_changement(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"), piece("echec"))
    page = ecran.page
    ecran.repondre("ecrire_cote", ECRITURES["inchangee"])
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("14")
    page.keyboard.press("Control+Enter")
    page.get_by_role("button", name="echec ÉCHEC").click()
    ecran.relacher()
    attendre_appels(ecran, "generer", 1)
    assert ecran.appels("generer") == [{"nom": "exemple"}]


def test_une_saisie_refusee_repart_sur_l_empreinte_recalee(ecran: Ecran) -> None:
    cotes = lecture(("PAS", 1, "14.0", True), ("TOTAL", 2, "2 * PAS", False), ("JEU", 3, "0.2", True))
    ouvrir(ecran, piece("ok", "exemple", cotes=cotes))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran, "PAS").fill("15,5")
    page.keyboard.press("Enter")
    champ(ecran, "JEU").fill("abc")
    page.keyboard.press("Enter")
    ecran.relacher()
    attendre_appels(ecran, "ecrire_cote", 2)
    ecran.repondre("ecrire_cote", ECRITURES["saisie_invalide"])
    ecran.relacher()
    expect(champ(ecran, "JEU")).to_have_attribute("aria-invalid", "true")
    ecran.repondre("ecrire_cote", ECRITURES["ecrite"])
    champ(ecran, "JEU").fill("0,3")
    page.keyboard.press("Enter")
    attendre_appels(ecran, "ecrire_cote", 3)
    assert [a["empreinte"] for a in ecran.appels("ecrire_cote")] == [LUE, ECRITE, ECRITE]


def test_entree_pendant_l_ecriture_survit_a_une_liste_refaite(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "exemple"))
    page = ecran.page
    ecran.retenir("ecrire_cote")
    champ(ecran).fill("15,5")
    page.keyboard.press("Enter")
    champ(ecran).fill("16")
    page.keyboard.press("Enter")
    decalee = lecture(("PAS", 2, "14.0", True), ("TOTAL", 3, "2 * PAS", False), empreinte="e" * 64)
    emettre(ecran, piece("ok", "exemple", cotes=decalee))
    expect(champ(ecran)).to_be_focused()
    ecran.relacher()
    attendre_appels(ecran, "ecrire_cote", 2)
    appels = ecran.appels("ecrire_cote")
    assert [(a["saisie"], a["ligne"]) for a in appels] == [("15,5", 1), ("16", 2)]


# -- Terminal au clavier et au lecteur d'écran --------------------------------------------------


def test_la_barre_se_regle_au_clavier_ligne_a_ligne_dans_ses_bornes(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    _dans_le_terminal(ecran)
    barre = page.get_by_role("separator", name="hauteur du terminal")
    expect(barre).to_have_attribute("aria-valuemin", "6")
    expect(barre).to_have_attribute("aria-valuenow", "15")
    expect(barre).to_have_attribute("aria-valuetext", "15 lignes")
    plafond = int(barre.get_attribute("aria-valuemax") or 0)
    assert plafond > 16
    barre.focus()
    page.keyboard.press("ArrowUp")
    expect(barre).to_have_attribute("aria-valuenow", "16")
    # Focalisée, la barre s'écarte des bords de son anneau (2 px d'épaisseur, 2 px de décalage).
    cadre = barre.bounding_box()
    assert cadre and cadre["x"] >= 4 and cadre["x"] + cadre["width"] <= 1440 - 4, cadre
    attendre_appels(ecran, "terminal_taille", 1)
    assert ecran.appels("terminal_taille")[-1]["lignes"] == 16
    for _ in range(15):
        page.keyboard.press("ArrowDown")
    expect(barre).to_have_attribute("aria-valuenow", "6")
    expect(barre).to_be_focused()
    for _ in range(plafond):
        page.keyboard.press("ArrowUp")
    expect(barre).to_have_attribute("aria-valuenow", str(plafond))
    assert page.locator("#zone-3d").bounding_box()["height"] >= 160
    page.wait_for_timeout(100)
    assert ecran.appels("terminal_taille")[-1]["lignes"] == plafond
    # Les flèches de la barre ne changent pas de pièce et ne vont pas au programme.
    assert ecran.appels("terminal_ecrire") == []


def test_la_barre_est_grisee_avec_sa_raison_quand_le_repli_s_impose(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    ouvrir(ecran, piece("echec", "en_cours"))
    page = ecran.page
    _dans_le_terminal(ecran, "echec")
    barre = page.locator("#barre")
    expect(barre).to_have_attribute("aria-disabled", "false")
    # La trace de l'ÉCHEC dépliée d'office ne laisse plus 6 lignes.
    page.set_viewport_size({"width": 1100, "height": 520})
    expect(page.get_by_role("button", name="Déplier")).to_be_focused()
    expect(barre).to_be_attached()
    expect(barre).to_have_attribute("aria-disabled", "true")
    expect(barre).to_have_attribute("aria-valuetext", "replié")
    expect(barre).to_have_accessible_description("replier la trace pour 6 lignes")
    avant = barre.get_attribute("aria-valuenow")
    tailles = len(ecran.appels("terminal_taille"))
    page.keyboard.press("Shift+Tab")
    expect(barre).to_be_focused()
    page.keyboard.press("ArrowUp")
    page.keyboard.press("ArrowDown")
    expect(barre).to_have_attribute("aria-valuenow", avant or "")
    page.wait_for_timeout(100)
    assert len(ecran.appels("terminal_taille")) == tailles
    expect(page.locator("#terminal")).to_have_class(re.compile(r"\breplie\b"))


def test_un_repli_choisi_cache_la_barre(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    _dans_le_terminal(ecran)
    page.get_by_role("button", name="Replier").click()
    expect(page.locator("#barre")).to_be_hidden()
    # Replié, F6 mène à « Déplier », pas à un xterm invisible.
    _sur_la_liste(ecran)
    page.keyboard.press("F6")
    expect(page.get_by_role("button", name="Déplier")).to_be_focused()


def test_l_ordre_de_tabulation_passe_par_la_barre_et_le_terminal(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    _dans_le_terminal(ecran)
    page.evaluate("document.activeElement.blur()")
    vus: list[str] = []
    for _ in range(60):
        page.keyboard.press("Tab")
        vus.append(focus(ecran))
        if vus[-1] == "xterm-helper-textarea":
            break
    # Vues et cotes, barre, « Replier », « Fermer », puis le terminal, qui garde Tab.
    assert vus[-4:] == ["barre", "replier", "fermer-terminal", "xterm-helper-textarea"], vus
    assert vus.index("colonne") < vus.index("cote-0") < vus.index("barre"), vus
    # Le terminal vient juste avant l'en-tête.
    page.get_by_role("button", name="Relancer").focus()
    page.keyboard.press("Shift+Tab")
    expect(saisie(ecran)).to_be_focused()
    # La zone de saisie d'xterm.js est invisible : l'anneau ambre se pose sur la sortie.
    corps = page.locator(".corps-terminal")
    expect(corps).to_have_css("outline-style", "solid")
    expect(corps).to_have_css("outline-color", ACTION)
    page.keyboard.press("F6")
    expect(corps).to_have_css("outline-style", "none")


def test_une_sortie_finie_ne_prend_ni_tabulation_ni_frappe(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    _dans_le_terminal(ecran)
    ecran.sortir("en_cours", "")
    emettre(ecran, piece("en_cours", terminal=TERMINAUX["shell_en_echec"]))
    ouvrir_terminal = page.get_by_role("button", name="Ouvrir le terminal de en_cours")
    expect(ouvrir_terminal).to_be_focused()
    vus = []
    for _ in range(3):
        page.keyboard.press("Tab")
        vus.append(focus(ecran))
    assert vus == ["replier", "fermer-terminal", "generer"], vus
    # F6 rejoint le bouton d'ouverture, pas la sortie finie.
    _sur_la_liste(ecran)
    page.keyboard.press("F6")
    expect(ouvrir_terminal).to_be_focused()
    # Atteinte à la souris, la sortie finie laisse Tab à la page et n'écrit rien.
    frappes = len(ecran.appels("terminal_ecrire"))
    page.locator('.ecran-terminal[data-nom="en_cours"] .xterm-screen').click()
    expect(saisie(ecran)).to_be_focused()
    expect(saisie(ecran)).to_have_attribute("aria-readonly", "true")
    page.keyboard.press("a")
    # Ses touches reviennent à l'Établi : Ctrl+Entrée génère, comme ailleurs.
    page.keyboard.press("Control+Enter")
    attendre_appels(ecran, "generer", 1)
    page.keyboard.press("Tab")
    expect(saisie(ecran)).not_to_be_focused()
    _rien_au_programme(ecran, frappes)


def test_la_zone_du_terminal_est_nommee_et_son_en_tete_annonce(ecran: Ecran) -> None:
    ouvrir(ecran, piece("en_cours"), piece("ok"))
    page = ecran.page
    titre = page.locator("#titre-terminal")
    expect(page.get_by_role("region", name="terminal de en_cours")).to_have_count(1)
    expect(titre).to_have_attribute("aria-live", "polite")
    expect(titre).to_have_attribute("aria-atomic", "true")
    # Sans texte, l'en-tête reste dans l'arbre d'accessibilité : ce qui y arrive s'annonce.
    expect(titre).to_be_attached()
    assert titre.get_attribute("hidden") is None
    _dans_le_terminal(ecran)
    expect(titre).to_have_text("terminal · en_cours agy")
    expect(page.get_by_role("textbox", name="saisie du terminal de en_cours")).to_be_focused()
    ligne_piece = page.locator('.ligne-piece[data-nom="en_cours"] .lecteur')
    expect(ligne_piece).to_have_text(re.compile(", terminal ouvert$"))
    terminal = TERMINAUX["agy_introuvable"]
    emettre(ecran, piece("en_cours", terminal=terminal), piece("ok"))
    expect(titre).to_have_text(f"terminal · en_cours shell · {terminal['message']}")
    page.get_by_role("button", name="ok OK").click()
    expect(page.get_by_role("region", name="terminal de ok")).to_have_count(1)


def test_a_la_plus_grande_hauteur_fleche_haut_garde_la_hauteur_choisie(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    _dans_le_terminal(ecran)
    barre = page.locator("#barre")
    # Le terminal qui a le focus rétrécit sous ses 15 lignes : la barre est à son plafond.
    page.set_viewport_size({"width": 1440, "height": 600})
    page.wait_for_function("() => document.querySelector('.ecran-terminal').xterm.rows < 15")
    assert barre.get_attribute("aria-valuenow") == barre.get_attribute("aria-valuemax")
    barre.focus()
    page.keyboard.press("ArrowUp")
    page.set_viewport_size({"width": 1440, "height": 900})
    expect(barre).to_have_attribute("aria-valuenow", "15")


def test_f6_sans_rendu_webgl_va_a_l_en_tete_du_terminal(ecran: Ecran) -> None:
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    _dans_le_terminal(ecran)
    page.locator(".ecran-terminal").evaluate("e => e.classList.add('sans-rendu')")
    _sur_la_liste(ecran)
    page.keyboard.press("F6")
    expect(page.get_by_role("button", name="Replier")).to_be_focused()


def test_f6_tenue_n_agit_qu_une_fois(ecran: Ecran) -> None:
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    _dans_le_terminal(ecran)
    _sur_la_liste(ecran)
    page.keyboard.press("F6")
    expect(saisie(ecran)).to_be_focused()
    page.evaluate(
        """() => document.activeElement.dispatchEvent(
      new KeyboardEvent("keydown", { key: "F6", repeat: true, bubbles: true, cancelable: true }))"""
    )
    expect(saisie(ecran)).to_be_focused()


def test_le_bandeau_de_fermeture_reprend_echap_et_f6_au_terminal(ecran: Ecran) -> None:
    ouvrir(ecran, piece("en_cours"))
    page = ecran.page
    _dans_le_terminal(ecran)
    fermer_la_fenetre(ecran, 1)
    annuler = page.locator("#annuler-fermeture")
    expect(annuler).to_be_focused()
    # Revenu au terminal par Tab, F6 ramène au bandeau, Échap l'annule ; rien au programme.
    saisie(ecran).focus()
    page.keyboard.press("F6")
    expect(annuler).to_be_focused()
    saisie(ecran).focus()
    page.keyboard.press("a")
    page.keyboard.press("Escape")
    expect(page.locator("#fermeture")).to_be_hidden()
    _rien_au_programme(ecran, 0)


def test_la_fin_du_terminal_d_une_piece_disparue_rend_le_focus_a_la_liste(ecran: Ecran) -> None:
    champs = {"filiere": None, "cotes": None, "export": None, "disparue": True}
    vieille = piece("disparue_en_cours", "vieille", terminal=TERMINAUX["piece_disparue"], **champs)
    ouvrir(ecran, piece("ok"), vieille)
    page = ecran.page
    page.locator('.ligne-piece[data-nom="vieille"]').click()
    attendre_appels(ecran, "terminal_ouvrir", 1)
    page.wait_for_function(
        "() => document.querySelector('.ecran-terminal[data-nom=\"vieille\"]:not(.cache)')"
    )
    page.locator('.ligne-piece[data-nom="vieille"]').focus()
    page.keyboard.press("F6")
    expect(saisie(ecran, "vieille")).to_be_focused()
    emettre(ecran, piece("ok"), {**vieille, "terminal": TERMINAUX["aucun"]})
    ecran.sortir("vieille", "")
    expect(page.locator('.ligne-piece[aria-current="true"]')).to_be_focused()


# -- Bandeau de fermeture de la fenêtre ----------------------------------------------------------

# Textes formés par le cœur, lus dans la sortie de référence de cargo test : l'écran les pose tels
# quels.
FERMETURES = [demande["message"] for demande in banc.FERMETURES]


def fermer_la_fenetre(ecran: Ecran, demande: int, message: str = FERMETURES[0]) -> None:
    """Pousse la demande de bandeau du cœur, comme une croix de la fenêtre."""
    ecran.page.evaluate(
        "(p) => window.__BOUCHON__.emettre('fermeture', p)",
        {"demande": demande, "message": message},
    )


@pytest.mark.parametrize("message", FERMETURES)
def test_le_bandeau_de_fermeture_dit_le_texte_du_coeur_et_s_accuse(
    ecran: Ecran, message: str
) -> None:
    ouvrir(ecran, piece("ok"))
    ecran.page.get_by_role("button", name="ok OK").focus()
    fermer_la_fenetre(ecran, 1, message)
    bandeau = ecran.page.get_by_role("alertdialog", name=message)
    expect(bandeau).to_be_visible()
    assert focus(ecran) == "annuler-fermeture"
    assert ecran.appels("fermeture_montree") == [{"demande": 1}]
    entete = ecran.page.locator(".entete").bounding_box()
    vu = bandeau.bounding_box()
    assert entete and vu and vu["y"] >= entete["y"] + entete["height"]


def test_une_seconde_demande_pendant_le_bandeau_ne_change_rien_mais_s_accuse(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    fermer_la_fenetre(ecran, 1)
    quitter = ecran.page.get_by_role("button", name="Quitter")
    quitter.focus()
    fermer_la_fenetre(ecran, 2, FERMETURES[2])
    expect(ecran.page.get_by_role("alertdialog")).to_have_accessible_name(FERMETURES[0])
    assert focus(ecran) == "quitter"
    assert ecran.appels("fermeture_montree") == [{"demande": 1}, {"demande": 2}]
    assert ecran.appels("quitter") == []


def test_echap_annule_le_bandeau_et_rend_le_focus(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    ligne_ok = ecran.page.get_by_role("button", name="ok OK")
    ligne_ok.focus()
    fermer_la_fenetre(ecran, 1)
    ecran.page.keyboard.press("Escape")
    expect(ecran.page.get_by_role("alertdialog")).to_be_hidden()
    expect(ligne_ok).to_be_focused()
    # Une nouvelle croix remontre le bandeau, avec son propre accusé.
    fermer_la_fenetre(ecran, 2)
    expect(ecran.page.get_by_role("alertdialog")).to_be_visible()
    assert focus(ecran) == "annuler-fermeture"
    assert ecran.appels("fermeture_montree") == [{"demande": 1}, {"demande": 2}]
    assert ecran.appels("quitter") == []


def test_annuler_et_quitter_au_clic(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    page = ecran.page
    fermer_la_fenetre(ecran, 1)
    page.get_by_role("button", name="Annuler").click()
    expect(page.get_by_role("alertdialog")).to_be_hidden()
    assert ecran.appels("quitter") == []
    fermer_la_fenetre(ecran, 2)
    page.get_by_role("button", name="Quitter").click()
    attendre_appels(ecran, "quitter", 1)


def test_annuler_rend_le_focus_a_la_liste_si_son_element_a_disparu(ecran: Ecran) -> None:
    ouvrir(ecran, piece("en_cours", "gachette"))
    page = ecran.page
    page.get_by_role("button", name="Arrêter").focus()
    fermer_la_fenetre(ecran, 1)
    emettre(ecran, piece("ok", "gachette"))
    expect(page.get_by_role("button", name="Arrêter")).to_be_hidden()
    page.keyboard.press("Escape")
    expect(page.get_by_role("alertdialog")).to_be_hidden()
    expect(page.locator(".ligne-piece[data-nom='gachette']")).to_be_focused()


def test_le_bandeau_se_fige_pendant_quitter_et_revient_sur_un_refus(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok"))
    page = ecran.page
    ecran.retenir("quitter")
    fermer_la_fenetre(ecran, 1)
    page.get_by_role("button", name="Quitter").click()
    expect(page.get_by_role("button", name="Annuler")).to_be_disabled()
    page.keyboard.press("Escape")
    expect(page.get_by_role("alertdialog")).to_be_visible()
    page.evaluate("() => { window.__BOUCHON__.refus = { quitter: 'refusé' }; }")
    ecran.relacher()
    expect(page.get_by_role("button", name="Quitter")).to_be_enabled()
    expect(page.locator("#refus")).to_have_text("✗ Quitter : refusé")
    assert ecran.appels("quitter") == [{}]


def test_formulaire_nouvelle_piece_clavier_et_en_vol(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "gachette"))
    page = ecran.page
    # Entrée sur champ vide affiche « nom requis ».
    page.locator("#nouvelle").click()
    page.keyboard.press("Enter")
    expect(page.locator("#erreur-nouvelle")).to_have_text("nom requis")
    assert ecran.appels("creer_piece") == []
    # Ctrl+Enter dans le formulaire ne lance pas generer().
    page.locator("#nom-nouvelle").fill("support_x")
    page.keyboard.press("Control+Enter")
    assert ecran.appels("generer") == []

    # Enter sur Annuler referme et rend le focus à + Nouvelle pièce.
    page.locator("#annuler-nouvelle").focus()
    page.keyboard.press("Enter")
    expect(page.locator("#formulaire-nouvelle")).to_be_hidden()
    expect(page.locator("#nouvelle")).to_be_focused()

    # Escape hors du bloc ne ferme pas le formulaire, mais le ferme depuis l'intérieur.
    page.locator("#nouvelle").click()
    page.locator("#nom-nouvelle").fill("support_x")
    page.locator("#ligne-etat").focus()
    page.keyboard.press("Escape")
    expect(page.locator("#formulaire-nouvelle")).to_be_visible()
    page.locator("#nom-nouvelle").focus()
    page.keyboard.press("Escape")
    expect(page.locator("#formulaire-nouvelle")).to_be_hidden()
    expect(page.locator("#nouvelle")).to_be_focused()

    # En vol : champ désactivé, focus maintenu dans le bloc, Enter/Escape/clic ignorés.
    ecran.retenir("creer_piece")
    page.locator("#nouvelle").click()
    assert page.locator('input[name="filiere-nouvelle"]').count() == 0
    page.locator("#nom-nouvelle").fill("support_x")
    page.keyboard.press("Enter")
    attendre_appels(ecran, "creer_piece", 1)
    expect(page.locator("#nom-nouvelle")).to_be_disabled()
    expect(page.locator("#creer-nouvelle")).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#annuler-nouvelle")).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#creer-nouvelle")).to_be_focused()
    page.keyboard.press("Enter")
    page.keyboard.press("Control+Enter")
    page.keyboard.press("Escape")
    page.locator("#creer-nouvelle").click(force=True)
    page.locator("#annuler-nouvelle").click(force=True)
    expect(page.locator("#formulaire-nouvelle")).to_be_visible()
    assert len(ecran.appels("creer_piece")) == 1
    assert ecran.appels("generer") == []
    ecran.relacher()
    expect(page.locator("#formulaire-nouvelle")).to_be_hidden()
    # Défaut de creer_piece sans support_x : ne le sélectionne pas ni n'ouvre son terminal.
    expect(page.locator("#nom-piece")).to_have_text("gachette")
    assert ecran.appels("terminal_ouvrir") == []


def test_arbre_lot_fleches_droite_gauche_haut_bas_et_roving_tabindex(ecran: Ecran) -> None:
    lot_item = banc.lot(
        "cadeau_didier",
        [piece("ok", "cadeau_didier/boulon"), piece("ok", "cadeau_didier/socle")],
    )
    ouvrir(ecran, lot_item, piece("ok", "rafale"))
    page = ecran.page
    ligne_lot = page.locator('.ligne-piece[data-nom="cadeau_didier"]')
    ligne_lot.focus()

    # Lot replié : ArrowDown saute les sous-pièces cachées vers rafale.
    page.keyboard.press("ArrowDown")
    expect(page.locator('.ligne-piece[data-nom="rafale"]')).to_be_focused()
    expect(page.locator("#nom-piece")).to_have_text("rafale")

    # Retour sur le lot puis ArrowRight : déplie le lot et enregistre lots_deplies.
    page.keyboard.press("ArrowUp")
    expect(ligne_lot).to_be_focused()
    page.keyboard.press("ArrowRight")
    expect(page.locator("#sous-cadeau_didier")).to_be_visible()
    expect(ligne_lot).to_have_attribute("aria-expanded", "true")
    expect(ligne_lot).to_be_focused()
    assert ecran.appels("noter_preferences")[-1]["preferences"]["lots_deplies"] == ["cadeau_didier"]

    # ArrowDown parcourt les sous-pièces puis rafale.
    page.keyboard.press("ArrowDown")
    expect(page.locator('.ligne-piece[data-nom="cadeau_didier/boulon"]')).to_be_focused()
    page.keyboard.press("ArrowDown")
    expect(page.locator('.ligne-piece[data-nom="cadeau_didier/socle"]')).to_be_focused()
    assert page.locator(".ligne-piece[tabindex='0']").evaluate_all(
        "(b) => b.map((x) => x.dataset.nom)"
    ) == ["cadeau_didier/socle"]

    # ArrowLeft depuis une sous-pièce remonte au lot parent.
    page.keyboard.press("ArrowLeft")
    expect(ligne_lot).to_be_focused()
    expect(page.locator("#nom-piece")).to_have_text("cadeau_didier")

    # ArrowLeft sur un lot déplié le replie.
    page.keyboard.press("ArrowLeft")
    expect(page.locator("#sous-cadeau_didier")).to_be_hidden()
    expect(ligne_lot).to_have_attribute("aria-expanded", "false")
    assert ecran.appels("noter_preferences")[-1]["preferences"]["lots_deplies"] == []


def test_replier_lot_avec_sous_piece_selectionnee_transfere_selection_et_tabindex(ecran: Ecran) -> None:
    lot_item = banc.lot(
        "cadeau_didier",
        [piece("ok", "cadeau_didier/boulon"), piece("ok", "cadeau_didier/socle")],
    )
    banc.ouvrir(
        ecran,
        lot_item,
        piece("ok", "rafale"),
        choisie="cadeau_didier/boulon",
        lots_deplies=["cadeau_didier"],
    )
    page = ecran.page
    expect(page.locator("#nom-piece")).to_have_text("cadeau_didier / boulon")
    expect(page.locator('.ligne-piece[data-nom="cadeau_didier/boulon"]')).to_have_attribute(
        "tabindex", "0"
    )

    # Focaliser explicitement la sous-pièce avant le clic chevron (déterministe WebKit/Chromium).
    page.locator('.ligne-piece[data-nom="cadeau_didier/boulon"]').focus()
    page.locator('.item-lot[data-lot="cadeau_didier"] .bascule-lot').click()
    expect(page.locator("#sous-cadeau_didier")).to_be_hidden()
    expect(page.locator("#nom-piece")).to_have_text("cadeau_didier")
    ligne_lot = page.locator('.ligne-piece[data-nom="cadeau_didier"]')
    expect(ligne_lot).to_have_attribute("aria-current", "true")
    expect(ligne_lot).to_have_attribute("tabindex", "0")
    expect(ligne_lot).to_be_focused()
    assert page.locator(".ligne-piece[tabindex='0']").count() == 1
    # La liste reste atteignable par Tab depuis l'extérieur.
    page.locator("#nouvelle").focus()
    page.keyboard.press("Shift+Tab")
    expect(ligne_lot).to_be_focused()


def test_sous_piece_edite_cote_et_generer_fonctionne(ecran: Ecran) -> None:
    lot_item = banc.lot(
        "cadeau_didier",
        [piece("ok", "cadeau_didier/boulon"), piece("ok", "cadeau_didier/socle")],
    )
    banc.ouvrir(
        ecran,
        lot_item,
        choisie="cadeau_didier/boulon",
        lots_deplies=["cadeau_didier"],
    )
    page = ecran.page
    champ = page.locator("#cote-0")
    champ.fill("16")
    champ.press("Enter")
    attendre_appels(ecran, "ecrire_cote", 1)
    assert ecran.appels("ecrire_cote")[0]["nom"] == "cadeau_didier/boulon"
    assert ecran.appels("ecrire_cote")[0]["saisie"] == "16"

    page.locator("#ligne-etat").focus()
    page.keyboard.press("Control+Enter")
    assert ecran.appels("generer") == [{"nom": "cadeau_didier/boulon"}]
