"""Établi : chaque état, les replis de la zone 3D, les mises en page, le contraste et le texte non
fiable, sur les sorties de référence d'`affichage()`."""

import datetime
import re
from typing import Any
from urllib.parse import quote

import pytest
import banc
from banc import (
    AFFICHAGES,
    PREFERENCES,
    RACINE,
    TRACE,
    UI,
    Ecran,
    atelier,
    emettre,
    ligne,
    piece,
    png,
    reponses_par_defaut,
)
from playwright.sync_api import expect

# Fin du run dans les états d'exemple, plus 12 s : « il y a 12 s ».
MAINTENANT = datetime.datetime.fromisoformat("2026-12-08T16:30:16+01:00")
DERNIER_REUSSI = "dernier rendu réussi, pas la version actuelle"
# La zone 3D et les 4 vues PNG de premier rang, celles qu'un run grise.
GRISES = ".contenu-3d.grise, .vignette:not([data-secondaire]) img.grise"
SEUIL_DE_CONTRASTE = 6.0  # DESIGN.md


def ouvrir(ecran: Ecran, *cas: str | dict[str, Any], choisie: str | None = None, **options: Any) -> None:
    """Ouvre l'Établi sur les pièces `cas`, la pièce `choisie` (sinon la première) affichée,
    l'horloge figée à `MAINTENANT`."""
    ecran.page.clock.install(time=MAINTENANT)
    banc.ouvrir(ecran, *cas, choisie=choisie, **options)


def bandeau(ecran: Ecran, region: str) -> str | None:
    element = ecran.page.locator(f"{region} .bandeau")
    return element.inner_text() if element.is_visible() else None


# Une ligne par état, depuis un démarrage à froid : ligne d'état, marque et bandeau
# de la 3D, marque et bandeau des PNG, message de la zone 3D.
ETATS = {
    "jamais": ("○ jamais généré", "vide", None, "vide", None, "jamais générée"),
    # Le chrono du run, parti à 16:30:00.
    "en_cours": ("↻ en cours · 0:16", "en cours", "en cours", "en cours", "en cours", None),
    "en_attente_terminal": (
        "… en attente · terminal",
        "en cours",
        "en cours",
        "en cours",
        "en cours",
        None,
    ),
    "ok": ("✓ OK · il y a 12 s", "nette", None, "nette", None, None),
    "avertissement": (
        "! AVERTISSEMENT · 1 écart · il y a 12 s",
        "nette",
        None,
        "nette",
        None,
        None,
    ),
    "echec": (
        "✗ ÉCHEC · 1 écart · il y a 12 s",
        "dernier réussi",
        None,
        "nette",
        None,
        "pas de STL : régénérer",
    ),
    "interrompu": (
        "■ interrompu · il y a 12 s",
        "périmé",
        None,
        "nette",
        None,
        "pas de STL : régénérer",
    ),
    "perime": ("△ périmé · jeux.py · il y a 12 s", "périmé", "périmé", "périmé", "périmé", None),
    "illisible": (
        "? état illisible · champ manquant : fin",
        "nette",
        None,
        "nette",
        None,
        "pas de STL : régénérer",
    ),
}


@pytest.mark.parametrize("cas", ETATS)
def test_chaque_etat_montre_ses_marques(ecran: Ecran, cas: str) -> None:
    attendu_ligne, marque_3d, bandeau_3d, marque_png, bandeau_png, message = ETATS[cas]
    ouvrir(ecran, cas)
    page = ecran.page
    assert ligne(ecran) == attendu_ligne
    expect(page.locator("#zone-3d")).to_have_attribute("data-marque", marque_3d)
    expect(page.locator("#vues")).to_have_attribute("data-marque", marque_png)
    assert bandeau(ecran, "#zone-3d") == bandeau_3d
    assert bandeau(ecran, "#vues") == bandeau_png
    texte_3d = page.locator(".texte-3d")
    assert (texte_3d.inner_text() if texte_3d.is_visible() else None) == message
    grises = page.locator(GRISES)
    assert grises.count() == (5 if marque_3d == "en cours" else 0)
    # Vide : la zone 3D propose Générer, et aucune vue n'est montrée.
    expect(page.locator(".generer-3d")).to_be_visible(visible=cas == "jamais")
    images = page.locator(".vignette img:visible")
    assert images.count() == (4 if AFFICHAGES[cas]["pngs"] else 0)
    # Symbole de la liste, mot en infobulle et pour le lecteur d'écran.
    bouton = page.locator(".ligne-piece").first
    assert bouton.locator(".symbole").inner_text() == AFFICHAGES[cas]["symbole"]
    expect(bouton).to_have_attribute("title", f"{cas} · {AFFICHAGES[cas]['mot']}")
    expect(page.get_by_role("button", name=f"{cas} {AFFICHAGES[cas]['mot']}")).to_be_visible()


@pytest.mark.parametrize("cas", sorted(AFFICHAGES))
def test_chaque_sortie_de_reference_se_dessine_telle_quelle(ecran: Ecran, cas: str) -> None:
    reference = AFFICHAGES[cas]
    ouvrir(ecran, cas)
    assert ligne(ecran).startswith(f"{reference['symbole']} {reference['mot']}")
    if reference["detail"]:
        assert f" · {reference['detail']}" in ligne(ecran)
    expect(ecran.page.locator("#ligne-etat")).to_have_attribute("data-etat", reference["etat"])
    expect(ecran.page.locator("#zone-3d")).to_have_attribute("data-marque", reference["vue_3d"])
    expect(ecran.page.locator("#vues")).to_have_attribute("data-marque", reference["vues_png"])
    expect(ecran.page.get_by_role("button", name="Arrêter")).to_be_visible(
        visible=reference["arreter"]
    )
    if reference["vue_3d"] == "en cours":
        assert bandeau(ecran, "#zone-3d") == "en cours"


def test_les_vues_gardees_suivent_la_memoire_de_la_piece(ecran: Ecran) -> None:
    ouvrir(ecran, "ok")
    page = ecran.page
    zone = page.locator("#zone-3d")
    expect(zone).to_have_attribute("data-stl", "exemple/exemple.stl")
    dessus = page.locator('[data-vue="dessus"] img')
    adresse = dessus.get_attribute("src")
    assert adresse and "dessus.png" in adresse

    # Un run : pngs et stl à null, les dernières vues restent, grisées.
    emettre(ecran, piece("en_cours", "ok"))
    expect(page.locator("#ligne-etat")).to_have_attribute("data-etat", "en cours")
    expect(zone).to_have_attribute("data-stl", "exemple/exemple.stl")
    expect(dessus).to_be_visible()
    assert page.locator(GRISES).count() == 5
    assert not page.locator(".texte-3d").is_visible()

    # ÉCHEC : la 3D garde le dernier STL réussi sous son bandeau, les PNG sont ceux du run.
    emettre(ecran, piece("echec", "ok"))
    expect(page.locator("#ligne-etat")).to_have_attribute("data-etat", "ÉCHEC")
    expect(zone).to_have_attribute("data-stl", "exemple/exemple.stl")
    assert bandeau(ecran, "#zone-3d") == DERNIER_REUSSI
    assert bandeau(ecran, "#vues") is None
    assert page.locator(GRISES).count() == 0

    # Jamais généré (état supprimé) : la marque vide efface tout.
    emettre(ecran, piece("jamais", "ok"))
    expect(zone).to_have_attribute("data-stl", "")
    assert page.locator(".vignette img:visible").count() == 0


def test_l_evenement_l_emporte_et_le_premier_recu_est_trace(ecran: Ecran) -> None:
    ouvrir(ecran, "ok", "echec")
    assert ecran.appels("tracer_ecran") == [{"etape": "ecoute"}]
    ecran.emettre(atelier("echec", "ok"))
    expect(ecran.page.locator(".ligne-piece").first).to_have_attribute("data-nom", "echec")
    ecran.emettre(atelier("ok", "echec"))
    expect(ecran.page.locator(".ligne-piece").first).to_have_attribute("data-nom", "ok")
    assert ecran.appels("tracer_ecran") == [{"etape": "ecoute"}, {"etape": "recu"}]
    # La pièce affichée ne suit pas l'ordre de la liste.
    assert ecran.page.locator("#nom-piece").inner_text() == "ok"


def test_l_ouverture_reprend_la_derniere_piece_sans_rien_relancer(ecran: Ecran) -> None:
    reponses = reponses_par_defaut()
    reponses["atelier"] = atelier("ok", "echec_perime", "echec")
    reponses["preferences"] = PREFERENCES["piece_notee"]
    ecran.ouvrir(reponses)
    page = ecran.page
    expect(page.locator('.ligne-piece[aria-current="true"]')).to_have_attribute(
        "data-nom", "echec"
    )
    assert page.locator("#nom-piece").inner_text() == "echec"
    assert ecran.appels("generer") == []
    assert ecran.appels("noter_preferences") == []
    page.get_by_role("button", name="ok OK").click()
    assert page.locator("#nom-piece").inner_text() == "ok"
    assert ecran.appels("noter_preferences") == [
        {
            "preferences": {
                "derniere_piece": "ok",
                "vues_depliees": True,
                "hauteur_terminal": 15,
                "terminal_replie": False,
                "lots_deplies": [],
                "mode_lot_3d": "plateau",
            }
        }
    ]


def test_une_piece_disparue_s_affiche_sans_filiere_et_ne_se_note_pas(ecran: Ecran) -> None:
    disparue = piece("disparue_en_cours", "vieille", filiere=None, cotes=None, disparue=True)
    ouvrir(ecran, "ok", disparue)
    page = ecran.page
    page.locator('.ligne-piece[data-nom="vieille"]').click()
    assert page.locator("#nom-piece").inner_text() == "vieille"
    assert page.locator("#filiere").inner_text() == ""
    assert page.locator("#refus").is_hidden()
    assert ecran.appels("noter_preferences") == []


def test_une_piece_notee_disparue_ouvre_la_premiere(ecran: Ecran) -> None:
    reponses = reponses_par_defaut()
    reponses["preferences"] = {"derniere_piece": "disparue", "vues_depliees": False}
    ecran.ouvrir(reponses)
    assert ecran.page.locator("#nom-piece").inner_text() == "ok"


# Cas de repli de la zone 3D et des boutons, un test par cas.


def test_repli_webgl_indisponible_montre_l_iso_png(ecran: Ecran) -> None:
    ecran.page.add_init_script("HTMLCanvasElement.prototype.getContext = () => null;")
    ouvrir(ecran, "ok")
    page = ecran.page
    assert page.locator(".texte-3d").inner_text() == "vue 3D indisponible (WebGL)"
    repli = page.locator(".repli-iso")
    expect(repli).to_be_visible()
    assert "iso_avant_droite.png" in (repli.get_attribute("src") or "")
    assert bandeau(ecran, "#zone-3d") is None

    # L'iso PNG suit la marque des vues PNG, pas celle du STL : un ÉCHEC montre l'iso de
    # son run, sans le bandeau du dernier STL réussi.
    emettre(ecran, piece("echec", "ok"))
    expect(page.locator("#ligne-etat")).to_have_attribute("data-etat", "ÉCHEC")
    jeton = AFFICHAGES["echec"]["jeton"]
    assert (repli.get_attribute("src") or "").endswith(f"?jeton={quote(jeton, safe='')}")
    assert bandeau(ecran, "#zone-3d") is None
    emettre(ecran, piece("echec_perime", "ok"))
    assert bandeau(ecran, "#zone-3d") == bandeau(ecran, "#vues") == "périmé"
    emettre(ecran, piece("en_cours", "ok"))
    assert bandeau(ecran, "#zone-3d") == "en cours"
    expect(page.locator(".contenu-3d")).to_have_class(re.compile(r"\bgrise\b"))


def test_repli_stl_absent_au_redemarrage(ecran: Ecran) -> None:
    ouvrir(ecran, "echec")
    assert ecran.page.locator(".texte-3d").inner_text() == "pas de STL : régénérer"
    expect(ecran.page.locator("#zone-3d")).to_have_attribute("data-stl", "")
    assert bandeau(ecran, "#zone-3d") is None


def test_repli_generer_pendant_un_run_relance(ecran: Ecran) -> None:
    ouvrir(ecran, "en_cours")
    bouton = ecran.page.get_by_role("button", name="Relancer")
    expect(bouton).to_be_enabled()
    bouton.click()
    assert ecran.appels("generer") == [{"nom": "en_cours"}]


def test_repli_bambu_studio_absent(ecran: Ecran) -> None:
    ouvrir(ecran, "ok", bambu=False, exports={"ok": "exemple/exemple.step"})
    bouton = ecran.page.get_by_role("button", name="Bambu Studio")
    expect(bouton).to_be_disabled()
    expect(bouton).to_have_attribute("title", "Bambu Studio introuvable")


def test_repli_bambu_studio_sur_une_piece_en_echec(ecran: Ecran) -> None:
    ouvrir(ecran, "echec", bambu=True)
    bouton = ecran.page.get_by_role("button", name="Bambu Studio")
    expect(bouton).to_be_disabled()
    expect(bouton).to_have_attribute("title", "pas d'export")


def test_un_refus_de_bambu_studio_s_affiche(ecran: Ecran) -> None:
    reponses = reponses_par_defaut()
    reponses["atelier"] = atelier("ok", bambu=True, exports={"ok": "exemple/exemple.step"})
    reponses["preferences"] = {"derniere_piece": "ok", "vues_depliees": False}
    ecran.ouvrir(reponses, refus={"ouvrir_bambu": PIEGE})
    ecran.page.get_by_role("button", name="Bambu Studio").click()
    expect(ecran.page.locator("#refus")).to_have_text(f"✗ Bambu Studio : {PIEGE}")
    assert ecran.page.locator("#piege").count() == 0


def test_bambu_studio_ouvre_l_export_de_la_piece(ecran: Ecran) -> None:
    ouvrir(ecran, "ok", bambu=True, exports={"ok": "exemple/exemple.step"})
    bouton = ecran.page.get_by_role("button", name="Bambu Studio")
    expect(bouton).to_have_attribute("title", "ouvre exemple/exemple.step")
    bouton.click()
    assert ecran.appels("ouvrir_bambu") == [{"nom": "ok"}]


def _atelier_avec(pieces: list[dict[str, Any]], revision: int = 1) -> dict[str, Any]:
    return {**atelier(), "revision": revision, "pieces": pieces}


def test_nouvelle_piece_cree_selectionne_et_ouvre_le_terminal(ecran: Ecran) -> None:
    ecran.page.add_init_script(
        "window.__COPIES__ = 0;"
        "Object.defineProperty(navigator, 'clipboard', { value: { writeText: () => "
        "{ window.__COPIES__++; return Promise.resolve(); } } });"
    )
    ouvrir(ecran, "ok")
    page = ecran.page
    neuve = banc.ebauche("support_x")
    ecran.repondre("creer_piece", {"retour": _atelier_avec([piece("ok"), neuve], revision=2)})
    avant_prefs = len(ecran.appels("noter_preferences"))

    page.locator("#nouvelle").click()
    expect(page.locator("#nouvelle")).to_be_hidden()
    expect(page.locator("#formulaire-nouvelle")).to_be_visible()
    expect(page.locator("#nom-nouvelle")).to_be_focused()
    assert page.locator('input[name="filiere-nouvelle"]').count() == 0
    expect(page.locator(".aide-nouvelle")).to_have_text("agy choisit la filière et le découpage")
    expect(page.locator("#creer-nouvelle")).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#erreur-nouvelle")).to_be_hidden()

    page.locator("#nom-nouvelle").fill("support_x")
    expect(page.locator("#creer-nouvelle")).to_have_attribute("aria-disabled", "false")
    page.keyboard.press("Enter")

    attendre_appels(ecran, "creer_piece", 1)
    assert ecran.appels("creer_piece") == [{"nom": "support_x"}]
    expect(page.locator("#formulaire-nouvelle")).to_be_hidden()
    expect(page.locator("#nom-piece")).to_have_text("support_x")
    assert ligne(ecran) == "○ jamais généré · ébauche"
    assert len(ecran.appels("noter_preferences")) == avant_prefs + 1
    assert ecran.appels("noter_preferences")[-1]["preferences"]["derniere_piece"] == "support_x"
    attendre_appels(ecran, "terminal_ouvrir", 1)
    assert ecran.appels("terminal_ouvrir")[0]["nom"] == "support_x"
    assert ecran.appels("terminal_ouvrir")[0]["nouvelle"] is True
    assert ecran.appels("terminal_ouvrir")[0]["rattacher"] is False
    expect(xterm(ecran, "support_x").locator("textarea")).to_be_focused()
    assert page.evaluate("window.__COPIES__") == 0


def test_nouvelle_piece_validation_live_et_disparue(ecran: Ecran) -> None:
    disparue = avec_terminal("jamais", "fantome", "agy")
    disparue["disparue"] = True
    disparue["filiere"] = None
    banc.ouvrir(ecran, piece("ok", "existante"), disparue)
    page = ecran.page
    page.locator("#nouvelle").click()
    champ = page.locator("#nom-nouvelle")
    erreur = page.locator("#erreur-nouvelle")
    creer = page.locator("#creer-nouvelle")

    expect(erreur).to_be_hidden()
    for mauvais, attendu in [
        ("Test", "minuscules, chiffres et _"),
        ("1a", "minuscules, chiffres et _"),
        ("a-b", "minuscules, chiffres et _"),
        ("../x", "minuscules, chiffres et _"),
        ("existante", "déjà existante"),
        ("fantome", "un terminal porte encore ce nom"),
    ]:
        champ.fill(mauvais)
        expect(erreur).to_have_text(attendu)
        expect(creer).to_have_attribute("aria-disabled", "true")
    # Vider le champ après saisie affiche « nom requis » ; un affichage ne l'efface pas.
    champ.fill("")
    expect(erreur).to_have_text("nom requis")
    emettre(ecran, piece("ok", "existante"), disparue)
    expect(erreur).to_have_text("nom requis")
    creer.click(force=True)
    assert ecran.appels("creer_piece") == []


def test_nouvelle_piece_degradation_autre_fenetre(ecran: Ecran) -> None:
    ok = avec_terminal("ok", "ok", "autre_fenetre")
    neuve = avec_terminal("jamais", "support_x", "autre_fenetre")
    reponses = reponses_par_defaut()
    reponses["atelier"] = _atelier_avec([ok], revision=1)
    reponses["preferences"] = {
        "derniere_piece": "ok",
        "vues_depliees": False,
        "hauteur_terminal": 15,
        "terminal_replie": True,
    }
    ecran.ouvrir(reponses)
    page = ecran.page
    ecran.repondre("creer_piece", {"retour": _atelier_avec([ok, neuve], revision=2)})
    page.locator("#nouvelle").click()
    page.locator("#nom-nouvelle").fill("support_x")
    page.locator("#creer-nouvelle").click()
    expect(page.locator("#nom-piece")).to_have_text("support_x")
    expect(page.locator('.ligne-piece[data-nom="support_x"]')).to_be_focused()
    assert ecran.appels("terminal_ouvrir") == []
    assert ecran.appels("noter_preferences")[-1]["preferences"]["terminal_replie"] is True


def test_nouvelle_piece_ignore_affichage_obsolete(ecran: Ecran) -> None:
    ouvrir(ecran, "ok")
    page = ecran.page
    neuve = piece("jamais", "support_x")
    ecran.repondre("creer_piece", {"retour": _atelier_avec([piece("ok"), neuve], revision=5)})
    page.locator("#nouvelle").click()
    page.locator("#nom-nouvelle").fill("support_x")
    page.locator("#creer-nouvelle").click()
    expect(page.locator("#nom-piece")).to_have_text("support_x")
    # Événement antérieur (revision 3 < 5) sans la nouvelle pièce : ignoré.
    emettre(ecran, piece("ok"), revision=3)
    expect(page.locator("#nom-piece")).to_have_text("support_x")
    expect(page.locator('.ligne-piece[data-nom="support_x"]')).to_be_visible()

    # Course en vol : un affichage plus récent sans perdue l'emporte sur la réponse IPC.
    ecran.retenir("creer_piece")
    ecran.repondre("creer_piece", {"retour": _atelier_avec([piece("ok"), piece("jamais", "perdue")], revision=6)})
    page.locator("#nouvelle").click()
    page.locator("#nom-nouvelle").fill("perdue")
    page.locator("#creer-nouvelle").click()
    attendre_appels(ecran, "creer_piece", 2)
    emettre(ecran, piece("ok"), revision=10)
    ecran.relacher()
    expect(page.locator("#formulaire-nouvelle")).to_be_hidden()
    expect(page.locator("#nom-piece")).to_have_text("ok")
    assert ecran.appels("terminal_ouvrir")[-1]["nom"] == "support_x"


def test_nouvelle_piece_refus_rust_en_texte_et_deverrouille(ecran: Ecran) -> None:
    reponses = reponses_par_defaut()
    reponses["atelier"] = atelier("ok")
    ecran.ouvrir(reponses, refus={"creer_piece": PIEGE})
    page = ecran.page
    page.locator("#nouvelle").click()
    page.locator("#nom-nouvelle").fill("support_x")
    page.locator("#creer-nouvelle").click()
    expect(page.locator("#formulaire-nouvelle")).to_be_visible()
    expect(page.locator("#erreur-nouvelle")).to_have_text(PIEGE)
    assert page.locator("#piege").count() == 0
    expect(page.locator("#nom-nouvelle")).to_be_enabled()
    expect(page.locator("#nom-nouvelle")).to_be_focused()
    # Un événement affichage ultérieur n'efface pas l'erreur serveur affichée.
    emettre(ecran, piece("ok"))
    expect(page.locator("#erreur-nouvelle")).to_have_text(PIEGE)
    expect(page.locator("#nom-nouvelle")).to_have_attribute("aria-invalid", "true")


def test_nouvelle_piece_deplie_au_premier_montage_et_repli_force_bas(ecran: Ecran) -> None:
    page = ecran.page
    page.set_viewport_size({"width": 1100, "height": 480})
    reponses = reponses_par_defaut()
    reponses["atelier"] = atelier("ok")
    reponses["preferences"] = {
        "derniere_piece": "ok",
        "vues_depliees": False,
        "hauteur_terminal": 30,
        "terminal_replie": True,
    }
    ecran.ouvrir(reponses)
    neuve = piece("jamais", "support_x")
    ecran.repondre("creer_piece", {"retour": _atelier_avec([piece("ok"), neuve], revision=2)})
    avant_prefs = len(ecran.appels("noter_preferences"))
    page.locator("#nouvelle").click()
    page.locator("#nom-nouvelle").fill("support_x")
    page.locator("#creer-nouvelle").click()
    expect(page.locator("#terminal")).not_to_have_class(re.compile(r"\breplie\b"))
    expect(xterm(ecran, "support_x").locator("textarea")).to_be_focused()
    assert len(ecran.appels("noter_preferences")) == avant_prefs + 1
    assert ecran.appels("noter_preferences")[-1]["preferences"]["terminal_replie"] is False

    # Viewport trop bas pour 6 lignes : reste replié avec focus sur #replier.
    ecran.page.set_viewport_size({"width": 1100, "height": 340})
    ecran.ouvrir(reponses)
    ecran.repondre("creer_piece", {"retour": _atelier_avec([piece("ok"), neuve], revision=2)})
    page.locator("#nouvelle").click()
    page.locator("#nom-nouvelle").fill("support_x")
    page.locator("#creer-nouvelle").click()
    expect(page.locator("#terminal")).to_have_class(re.compile(r"\breplie\b"))
    expect(page.locator("#replier")).to_be_focused()


def test_nouvelle_piece_echec_terminal_ne_laisse_pas_force_bloque(ecran: Ecran) -> None:
    page = ecran.page
    page.set_viewport_size({"width": 1100, "height": 480})
    reponses = reponses_par_defaut()
    reponses["atelier"] = atelier("ok")
    reponses["preferences"] = {
        "derniere_piece": "ok",
        "vues_depliees": False,
        "hauteur_terminal": 30,
        "terminal_replie": False,
    }
    ecran.ouvrir(reponses, refus={"terminal_ouvrir": "verrou pris"})
    neuve = piece("jamais", "support_x")
    ecran.repondre("creer_piece", {"retour": _atelier_avec([piece("ok"), neuve], revision=2)})
    page.locator("#nouvelle").click()
    page.locator("#nom-nouvelle").fill("support_x")
    page.locator("#creer-nouvelle").click()
    expect(page.locator("#refus")).to_have_text("✗ terminal : verrou pris")
    # L'ouverture suivante d'un terminal normal respecte le repli imposé (hauteur 30 > ~9 lignes).
    ecran.repondre("terminal_ouvrir", {"retour": None})
    page.locator("#ouvrir-terminal").click()
    expect(page.locator("#terminal")).to_have_class(re.compile(r"\breplie\b"))


# Mises en page, de la plus grande fenêtre à la plus petite.


@pytest.mark.parametrize(("largeur", "hauteur"), [(1440, 540), (1100, 480)])
def test_mise_en_page(ecran: Ecran, largeur: int, hauteur: int) -> None:
    ecran.page.set_viewport_size({"width": largeur, "height": hauteur})
    ouvrir(ecran, "ok", "echec", choisie="echec")
    page = ecran.page
    zone = page.locator("#zone-3d").bounding_box()
    assert zone and zone["width"] >= largeur / 2, zone
    assert page.evaluate("document.documentElement.scrollWidth") == largeur
    assert page.evaluate("document.documentElement.scrollHeight") == hauteur
    hauts = {round(page.locator(".vignette").nth(i).bounding_box()["y"]) for i in range(4)}
    # 2 × 2 à partir de 1400 px de large, une rangée au-dessus des cotes en dessous.
    assert len(hauts) == (2 if largeur >= 1400 else 1)
    cotes = page.get_by_role("region", name="cotes").bounding_box()
    assert cotes and cotes["y"] > max(hauts)
    # Sous 520 px de haut, la trace d'un ÉCHEC reste repliée.
    trace = page.locator("#trace")
    assert trace.evaluate("t => t.open") == (hauteur >= 520)
    for role, nom in [
        ("navigation", "pièces"),
        ("main", "pièce"),
        ("region", "vue 3D"),
        ("region", "vues"),
        ("region", "cotes"),
    ]:
        expect(page.get_by_role(role, name=nom)).to_be_visible()
    # Formulaire inline ouvert dans la colonne de 190 px : aucun débordement interne.
    page.locator("#nouvelle").click()
    expect(page.locator("#formulaire-nouvelle")).to_be_visible()
    assert page.evaluate("document.documentElement.scrollWidth") == largeur
    assert page.locator("nav.pieces").evaluate("e => e.scrollWidth <= e.clientWidth")
    # Contraste >= 6:1 y compris sur Créer désactivé et le message d'erreur.
    page.locator("#nom-nouvelle").fill("Invalide")
    expect(page.locator("#erreur-nouvelle")).to_be_visible()
    mesures = page.evaluate(
        """() => {
          const fond = (el) => {
            for (let n = el; n; n = n.parentElement) {
              const c = getComputedStyle(n).backgroundColor;
              if (c !== "rgba(0, 0, 0, 0)" && c !== "transparent") return c;
            }
            return getComputedStyle(document.body).backgroundColor;
          };
          return [".etiquette-nouvelle", "#nom-nouvelle", "#erreur-nouvelle", "#creer-nouvelle", "#annuler-nouvelle"]
            .map((s) => document.querySelector(s))
            .map((el) => ({ id: el.id || el.className, texte: getComputedStyle(el).color, fond: fond(el) }));
        }"""
    )
    for m in mesures:
        rapport = contraste(m["texte"], m["fond"])
        assert rapport >= SEUIL_DE_CONTRASTE, (round(rapport, 2), m)


@pytest.mark.parametrize("largeur", [1600, 1440, 1100])
def test_le_bandeau_des_vues_reste_dans_la_fenetre(ecran: Ecran, largeur: int) -> None:
    ecran.page.set_viewport_size({"width": largeur, "height": 480})
    # Formes de vraies vues d'out/ : larges, hautes, presque carrées.
    for vue, taille in {
        "dessus": (1500, 459),
        "face": (1500, 374),
        "droite": (1500, 1141),
        "iso_avant_droite": (1500, 751),
    }.items():
        ecran.sortie[f"exemple/{vue}.png"] = png(*taille)
    ouvrir(ecran, "echec_perime")
    page = ecran.page
    assert bandeau(ecran, "#vues") == "périmé"
    boite = page.locator("#vues .bandeau").bounding_box()
    assert boite and boite["y"] + boite["height"] <= 480, boite
    grille = page.locator("#vues .grille").bounding_box()
    assert grille and boite["y"] < grille["y"], "le bandeau précède les vues"
    hauteurs = {
        round(page.locator(".vignette img").nth(i).bounding_box()["height"]) for i in range(4)
    }
    assert len(hauteurs) == 1, hauteurs
    # La colonne défile quand les cotes passent sous le pli : elle se nomme et prend le focus.
    colonne = page.get_by_role("complementary", name="vues et cotes")
    expect(colonne).to_have_attribute("tabindex", "0")


def test_sans_png_aucune_legende_orpheline(ecran: Ecran) -> None:
    ouvrir(ecran, "jamais")
    assert ecran.page.locator(".vignette:visible").count() == 0


def test_la_region_annoncee_ne_se_repete_pas(ecran: Ecran) -> None:
    ouvrir(ecran, "ok", "echec")
    page = ecran.page
    page.evaluate(
        """() => {
      window.annonces = 0;
      new MutationObserver((m) => { window.annonces += m.length; })
        .observe(document.querySelector("#ligne-etat [aria-live]"),
                 { childList: true, subtree: true, characterData: true });
    }"""
    )
    # Seule l'autre pièce change : la ligne de la pièce affichée n'est pas réécrite.
    emettre(ecran, piece("ok"), piece("en_cours", "echec"))
    expect(page.get_by_role("button", name="echec en cours")).to_be_visible()
    assert page.evaluate("window.annonces") == 0
    emettre(ecran, piece("echec", "ok"), piece("en_cours", "echec"))
    expect(page.locator("#ligne-etat")).to_have_attribute("data-etat", "ÉCHEC")
    assert page.evaluate("window.annonces") > 0


CONTRASTES = """() => {
  const fond = (el) => {
    for (let n = el; n; n = n.parentElement) {
      const c = getComputedStyle(n).backgroundColor;
      if (c !== "rgba(0, 0, 0, 0)" && c !== "transparent") return c;
    }
    return getComputedStyle(document.body).backgroundColor;
  };
  const opacite = (el) => {
    let o = 1;
    for (let n = el; n; n = n.parentElement) o *= Number(getComputedStyle(n).opacity);
    return o;
  };
  const choisis = [
    "#ligne-etat .symbole", "#ligne-etat .mot", "#ligne-etat .detail", "#ligne-etat .age",
    ".ligne-piece .symbole", ".ligne-piece .nom", ".bandeau", ".texte-3d", "#lancement",
    ".trace .resume", ".trace .niveau", "#generer", "#bambu", "#nouvelle", ".liste-cotes dd",
    ".vignette figcaption", ".cotes .intitule", "#nom-piece", "#filiere", "#recadrer",
    "#plus-de-vues",
  ];
  return choisis.flatMap((s) => [...document.querySelectorAll(s)])
    .filter((el) => el.offsetParent !== null && el.textContent.trim())
    .map((el) => ({
      quoi: (el.id || el.className) + " " + el.textContent.trim().slice(0, 30),
      texte: getComputedStyle(el).color,
      fond: fond(el),
      opacite: opacite(el),
    }));
}"""


def _luminance(couleur: str) -> float:
    rouge, vert, bleu = (int(v) / 255 for v in re.findall(r"\d+", couleur)[:3])

    def canal(c: float) -> float:
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    return 0.2126 * canal(rouge) + 0.7152 * canal(vert) + 0.0722 * canal(bleu)


def contraste(a: str, b: str) -> float:
    claire, sombre = sorted((_luminance(a), _luminance(b)), reverse=True)
    return (claire + 0.05) / (sombre + 0.05)


def test_le_calcul_de_contraste_retrouve_design_md() -> None:
    assert contraste("rgb(239, 122, 114)", "rgb(27, 30, 34)") == pytest.approx(6.13, abs=0.01)
    assert contraste("rgb(0, 0, 0)", "rgb(255, 255, 255)") == pytest.approx(21.0)


@pytest.mark.parametrize("cas", [*ETATS, "erreur_usage"])
def test_chaque_etat_atteint_six_contre_un(ecran: Ecran, cas: str) -> None:
    lancement = piece(cas, lancement="uv introuvable")
    autres = [piece(c) for c in ETATS if c != cas]
    reponses = reponses_par_defaut()
    reponses["atelier"] = {**atelier("ok"), "pieces": [lancement, *autres]}
    reponses["preferences"] = {"derniere_piece": cas, "vues_depliees": False}
    ecran.page.clock.install(time=MAINTENANT)
    ecran.ouvrir(reponses)
    mesures = ecran.page.evaluate(CONTRASTES)
    assert len(mesures) > 10
    for mesure in mesures:
        assert mesure["opacite"] == 1, mesure
        rapport = contraste(mesure["texte"], mesure["fond"])
        assert rapport >= SEUIL_DE_CONTRASTE, (round(rapport, 2), mesure)


PIEGE = '<img src="x" id="piege">&lt;b&gt;'


def test_le_texte_venu_du_coeur_ne_devient_jamais_du_html(ecran: Ecran) -> None:
    reference = AFFICHAGES["echec"]
    affichage = {
        **reference,
        "detail": PIEGE,
        "message": PIEGE,
        "ecarts": [{"niveau": "ÉCHEC", "message": PIEGE}],
    }
    cotes = {
        "fichier": "piece.py",
        "empreinte": "0" * 64,
        "cotes": [{"ligne": 1, "litterale": False, "nom": "PAS", "texte": PIEGE}],
    }
    reponses = reponses_par_defaut()
    reponses["atelier"] = {
        **atelier("echec"),
        "ecartes": [PIEGE],
        "pieces": [
            piece("echec", affichage=affichage, lancement=PIEGE, cotes=cotes),
            piece("en_cours"),
        ],
    }
    reponses["preferences"] = {"derniere_piece": "echec", "vues_depliees": False}
    ecran.sortie["exemple.log"] = PIEGE.encode()
    refus = {commande: PIEGE for commande in ("generer", "arreter", "ouvrir_bambu")}
    ecran.ouvrir(reponses, refus=refus)
    page = ecran.page
    expect(page.locator(".journal")).to_have_text(PIEGE)
    assert PIEGE in ligne(ecran)
    expect(page.locator(".trace .message")).to_have_text(PIEGE)
    expect(page.locator(".ecarts li")).to_have_text(f"ÉCHEC : {PIEGE}")
    expect(page.locator("#lancement")).to_have_text(f"✗ lancement impossible : {PIEGE}")
    expect(page.locator("#ecartes")).to_have_text(f"écartés : {PIEGE}")
    expect(page.locator(".liste-cotes dd")).to_have_text(PIEGE)
    page.get_by_role("button", name="Générer").click()
    expect(page.locator("#refus")).to_have_text(f"✗ Générer : {PIEGE}")
    page.get_by_role("button", name="en_cours en cours").click()
    page.get_by_role("button", name="Arrêter").click()
    expect(page.locator("#refus")).to_have_text(f"✗ Arrêter : {PIEGE}")
    assert page.locator("#piege").count() == 0
    assert page.locator("b").count() == 0


def test_un_refus_au_demarrage_s_affiche(ecran: Ecran) -> None:
    ecran.ouvrir(refus={"atelier": "atelier illisible"})
    expect(ecran.page.locator("#refus")).to_have_text("✗ démarrage : atelier illisible")


def test_des_preferences_illisibles_n_empechent_pas_de_dessiner(ecran: Ecran) -> None:
    reponses = reponses_par_defaut()
    reponses["atelier"] = atelier("ok", "echec")
    ecran.ouvrir(reponses, refus={"preferences": "préférences illisibles"})
    page = ecran.page
    expect(page.locator("#refus")).to_have_text("✗ préférences : préférences illisibles")
    assert page.locator("#nom-piece").inner_text() == "ok"
    assert page.locator(".ligne-piece").count() == 2


def test_l_age_du_rendu_reste_hors_de_la_region_annoncee(ecran: Ecran) -> None:
    ouvrir(ecran, "ok")
    page = ecran.page
    annonce = page.locator("#ligne-etat [aria-live]")
    assert annonce.count() == 1
    assert annonce.locator(".mot").inner_text() == "OK"
    assert annonce.locator(".age").count() == 0
    assert page.locator("#ligne-etat .age").inner_text().strip().startswith("· il y a")
    expect(page.locator("#nom-piece")).to_have_attribute("title", "ok")


def test_la_trace_lit_la_fin_du_log_par_le_protocole_asset(ecran: Ecran) -> None:
    ouvrir(ecran, "ok", "echec", choisie="echec")
    page = ecran.page
    expect(page.locator(".journal")).to_have_text(TRACE.decode())
    expect(page.locator(".trace .resume")).to_have_text("1 écart · trace")
    # Une pièce OK : trace repliée, lue seulement quand on la déplie.
    page.get_by_role("button", name="ok OK").click()
    assert page.locator("#trace").evaluate("t => t.open") is False
    # La trace d'une autre pièce ne reste jamais sous ce résumé.
    expect(page.locator(".journal")).to_have_text("")
    ecran.sortie["exemple.log"] = b"autre run\n"
    page.locator(".trace .resume").click()
    expect(page.locator(".journal")).to_have_text("autre run\n")


def test_un_lancement_impossible_s_affiche(ecran: Ecran) -> None:
    reponses = reponses_par_defaut()
    reponses["atelier"] = {
        **atelier("jamais"),
        "pieces": [piece("jamais", lancement="uv introuvable : l'installer, voir docs/postes.md")],
    }
    ecran.ouvrir(reponses)
    expect(ecran.page.locator("#lancement")).to_have_text(
        "✗ lancement impossible : uv introuvable : l'installer, voir docs/postes.md"
    )


def test_aucun_module_de_l_ecran_n_ecrit_du_html() -> None:
    interdits = re.compile(r"innerHTML|outerHTML|insertAdjacentHTML|document\.write|DOMParser")
    modules = list(UI.glob("*.js"))
    assert modules
    for module in modules:
        assert not interdits.search(module.read_text(encoding="utf-8")), module.name
    assert not (RACINE / "ide" / "ui" / "package.json").exists()


def test_les_regles_d_etat_viennent_du_coeur(ecran: Ecran) -> None:
    """Libellé de Générer, âge, trace et bandeaux suivent les champs du cœur, pas son état."""
    regles = {
        "relancer": True,
        "age": None,
        "trace_ouverte": True,
        "bandeau_3d": {"texte": "périmé", "meme_vide": True},
        "bandeau_png": {"texte": "en cours", "meme_vide": True},
    }
    ouvrir(ecran, piece("ok", affichage=regles))
    page = ecran.page
    expect(page.locator("#generer")).to_have_text("Relancer")
    assert page.locator("#ligne-etat .age").inner_text() == ""
    assert page.locator("#trace").evaluate("t => t.open") is True
    assert bandeau(ecran, "#zone-3d") == "périmé"
    assert bandeau(ecran, "#vues") == "en cours"


def test_survol_et_appui_changent_le_fond_des_controles_disponibles(ecran: Ecran) -> None:
    ouvrir(ecran, "ok", "echec")
    page = ecran.page
    fond = "(e) => getComputedStyle(e).backgroundColor"
    generer = page.locator("#generer")
    expect(generer).to_be_enabled()
    generer.hover()
    assert generer.evaluate(fond) == "rgb(245, 181, 102)"
    ligne = page.get_by_role("button", name="echec ÉCHEC")
    ligne.hover()
    assert ligne.evaluate(fond) == "rgb(24, 26, 30)"
    assert ligne.evaluate("(e) => getComputedStyle(e).borderLeftColor") == "rgb(44, 48, 54)"
    page.mouse.down()
    assert ligne.evaluate(fond) == "rgb(18, 20, 23)"
    page.mouse.up()
    # Le clic l'a affichée : elle ne réagit plus ni au survol ni à l'appui.
    expect(ligne).to_have_attribute("aria-current", "true")
    ligne.hover()
    page.mouse.down()
    assert ligne.evaluate(fond) == "rgb(21, 23, 26)"
    page.mouse.up()
    # Un bouton disponible et une vignette marquent le survol d'un bord.
    nouvelle = page.locator("#nouvelle")
    nouvelle.hover()
    assert nouvelle.evaluate("(e) => getComputedStyle(e).borderColor") == "rgb(163, 167, 173)"
    vignette = page.locator(".vignette:visible .ouvrir").first
    vignette.hover()
    assert "163, 167, 173" in vignette.evaluate("(e) => getComputedStyle(e).boxShadow")
    # Un bouton grisé ne réagit pas au survol.
    bambu = page.locator("#bambu")
    expect(bambu).to_have_attribute("aria-disabled", "true")
    bambu.hover()
    assert bambu.evaluate(fond) == "rgba(0, 0, 0, 0)"


# -- Terminal de la pièce, avec le vrai xterm.js et le faux terminal du bouchon -------------------

TERMINAUX = banc.TERMINAUX


def avec_terminal(cas: str, nom: str, terminal: str = "aucun", **champs: Any) -> dict[str, Any]:
    """La pièce `nom`, affichée comme `cas`, dont le terminal est dans l'état de référence
    `terminal` (`tests/fixtures/contrat/terminal/`)."""
    return piece(cas, nom, terminal=TERMINAUX[terminal], **champs)


def xterm(ecran: Ecran, nom: str) -> Any:
    """L'élément de l'xterm de `nom`."""
    return ecran.page.locator(f'.ecran-terminal[data-nom="{nom}"]')


def attendre_appels(ecran: Ecran, commande: str, n: int) -> list[dict[str, Any]]:
    """Attend `n` appels de `commande` au moins et les rend."""
    ecran.page.wait_for_function(
        "([c, n]) => window.__BOUCHON__.appels.filter((a) => a.commande === c).length >= n",
        arg=[commande, n],
    )
    return ecran.appels(commande)


def attendre_sortie(ecran: Ecran, nom: str, attendu: str) -> None:
    """Attend que le tampon de l'xterm de `nom` contienne `attendu`."""
    ecran.page.wait_for_function(
        """([nom, attendu]) => {
      const tampon = document.querySelector(`.ecran-terminal[data-nom="${nom}"]`)?.xterm?.buffer.active;
      if (!tampon) return false;
      let texte = "";
      for (let i = 0; i < tampon.length; i++) texte += tampon.getLine(i).translateToString(true) + "\\n";
      return texte.includes(attendu);
    }""",
        arg=[nom, attendu],
    )


def ouvrir_le_terminal(ecran: Ecran, *pieces: dict[str, Any], nom: str) -> None:
    """Ouvre le terminal de `nom` au clic, puis pousse l'affichage où il tourne agy."""
    page = ecran.page
    page.get_by_role("button", name=f"Ouvrir le terminal de {nom}").click()
    expect(xterm(ecran, nom)).not_to_have_class(re.compile(r"\bcache\b"))
    emettre(ecran, *[p if p["nom"] != nom else {**p, "terminal": TERMINAUX["agy"]} for p in pieces])


def test_aucun_terminal_ne_s_ouvre_a_la_selection_ni_au_demarrage(ecran: Ecran) -> None:
    demandes: list[str] = []
    ecran.page.on("request", lambda r: demandes.append(r.url))
    banc.ouvrir(ecran, avec_terminal("ok", "gachette"), avec_terminal("echec", "rafale"))
    page = ecran.page
    bouton = page.locator("#ouvrir-terminal")
    expect(bouton).to_have_text("Ouvrir le terminal de gachette")
    page.locator('.ligne-piece[data-nom="rafale"]').click()
    expect(bouton).to_have_text("Ouvrir le terminal de rafale")
    page.keyboard.press("ArrowUp")
    expect(bouton).to_have_text("Ouvrir le terminal de gachette")
    page.wait_for_timeout(400)
    assert ecran.appels("terminal_ouvrir") == []
    assert page.locator(".ecran-terminal").count() == 0
    # xterm.js ne se charge qu'à la première ouverture.
    assert not [d for d in demandes if "/xterm/" in d and d.endswith(".mjs")]


def test_ouvrir_montre_la_sortie_l_acquitte_et_pose_la_pastille(ecran: Ecran) -> None:
    pieces = [avec_terminal("ok", "gachette"), avec_terminal("ok", "rafale")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    [appel] = ecran.appels("terminal_ouvrir")
    assert appel["nom"] == "gachette" and appel["colonnes"] > 0 and appel["lignes"] == 15
    # À la demande : le cœur lance le programme s'il ne vit pas.
    assert appel["rattacher"] is False
    # Barre de défilement fine, à la largeur du jeton --defilement.
    assert xterm(ecran, "gachette").locator(".scrollbar.vertical").evaluate("e => e.offsetWidth") == 8
    ecran.sortir("gachette", "bonjour\r\n")
    attendre_sortie(ecran, "gachette", "bonjour")
    assert attendre_appels(ecran, "terminal_lu", 1) == [{"nom": "gachette", "octets": 9}]
    ligne_gachette = page.locator('.ligne-piece[data-nom="gachette"]')
    expect(ligne_gachette.locator(".pastille")).to_be_visible()
    expect(ligne_gachette.locator(".lecteur")).to_have_text(re.compile("terminal ouvert$"))
    expect(page.locator('.ligne-piece[data-nom="rafale"] .pastille')).to_be_hidden()
    expect(page.locator("#titre-terminal")).to_have_text("terminal · gachette agy")
    expect(xterm(ecran, "gachette").locator("textarea")).to_be_focused()
    # Les frappes partent au programme, dans l'ordre.
    page.keyboard.type("ls")
    assert [a["texte"] for a in attendre_appels(ecran, "terminal_ecrire", 2)] == ["l", "s"]


def test_une_sortie_suivie_de_sa_fin_ne_s_acquitte_pas(ecran: Ecran) -> None:
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    # La fin arrive avant que l'xterm ait écrit le dernier lot : son acquit irait au terminal suivant.
    page.evaluate("() => { window.__BOUCHON__.sortir('gachette', 'dernier'); window.__BOUCHON__.sortir('gachette', ''); }")
    attendre_sortie(ecran, "gachette", "dernier")
    page.wait_for_timeout(200)
    assert ecran.appels("terminal_lu") == []


def test_les_refus_du_terminal_se_disent_et_la_zone_reprend(ecran: Ecran) -> None:
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    refuser = "(r) => { window.__BOUCHON__.refus = r; }"
    # Ouvrir refusé : l'instance s'en va, le refus se dit, le bouton revient.
    page.evaluate(refuser, {"terminal_ouvrir": "pièce inconnue : gachette"})
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    expect(page.locator("#refus")).to_have_text("✗ terminal : pièce inconnue : gachette")
    expect(page.locator(".ecran-terminal")).to_have_count(0)
    expect(page.get_by_role("button", name="Ouvrir le terminal de gachette")).to_be_visible()
    # Écrire refusé : le refus se dit, la frappe suivante part quand même.
    page.evaluate(refuser, {"terminal_ecrire": "terminal fermé"})
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    xterm(ecran, "gachette").locator("textarea").focus()
    page.keyboard.type("a")
    expect(page.locator("#refus")).to_have_text("✗ terminal : terminal fermé")
    page.evaluate(refuser, {})
    page.keyboard.type("b")
    assert [a["texte"] for a in attendre_appels(ecran, "terminal_ecrire", 2)] == ["a", "b"]
    # Fermer refusé : le terminal reste ; sa fin venue d'ailleurs garde la dernière sortie.
    page.evaluate(refuser, {"terminal_fermer": "terminal fermé"})
    page.locator("#fermer-terminal").click()
    page.locator("#confirmer-terminal").click()
    expect(page.locator("#refus")).to_have_text("✗ terminal : terminal fermé")
    ecran.sortir("gachette", "fin\r\n")
    ecran.sortir("gachette", "")
    expect(xterm(ecran, "gachette")).to_have_class(re.compile(r"\bfinie\b"))


def test_changer_de_piece_garde_la_sortie_de_l_autre_terminal(ecran: Ecran) -> None:
    pieces = [avec_terminal("ok", "gachette"), avec_terminal("ok", "rafale")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    ecran.sortir("gachette", "avant\r\n")
    attendre_sortie(ecran, "gachette", "avant")
    page.locator('.ligne-piece[data-nom="rafale"]').click()
    expect(xterm(ecran, "gachette")).to_have_class(re.compile(r"\bcache\b"))
    expect(page.locator("#ouvrir-terminal")).to_have_text("Ouvrir le terminal de rafale")
    # Caché, son rendu est en pause.
    en_pause = "e => e.xterm._core._renderService._isPaused"
    page.wait_for_function(f"() => ({en_pause})(document.querySelector('.ecran-terminal[data-nom=gachette]'))")
    # Caché, il reçoit toujours sa sortie, sans renvoyer de taille.
    ecran.sortir("gachette", "pendant\r\n")
    attendre_sortie(ecran, "gachette", "pendant")
    page.locator('.ligne-piece[data-nom="gachette"]').click()
    expect(xterm(ecran, "gachette")).not_to_have_class(re.compile(r"\bcache\b"))
    page.wait_for_function(f"() => !({en_pause})(document.querySelector('.ecran-terminal[data-nom=gachette]'))")
    assert ecran.ecrit("gachette").split("\n")[:2] == ["avant", "pendant"]
    assert ecran.appels("terminal_taille") == []


def test_une_page_neuve_rattache_ses_terminaux_vivants_a_la_taille_de_la_zone(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    banc.ouvrir(
        ecran,
        avec_terminal("ok", "gachette", "agy"),
        avec_terminal("ok", "rafale", "shell"),
        avec_terminal("ok", "vase", "aucun"),
    )
    appels = attendre_appels(ecran, "terminal_ouvrir", 2)
    assert sorted(a["nom"] for a in appels) == ["gachette", "rafale"]
    assert {(a["colonnes"], a["lignes"]) for a in appels} == {(appels[0]["colonnes"], 15)}
    assert appels[0]["colonnes"] > 80
    # Rattacher seulement : une page neuve ne lance jamais de programme.
    assert {a["rattacher"] for a in appels} == {True}
    expect(xterm(ecran, "gachette")).not_to_have_class(re.compile(r"\bcache\b"))
    expect(xterm(ecran, "rafale")).to_have_class(re.compile(r"\bcache\b"))
    # Rattaché sans demande : le focus ne quitte pas la liste.
    expect(ecran.page.locator("#ouvrir-terminal")).to_be_hidden()
    assert not xterm(ecran, "gachette").locator("textarea").evaluate("t => t === document.activeElement")


def test_une_double_entree_n_ouvre_qu_un_terminal(ecran: Ecran) -> None:
    banc.ouvrir(ecran, avec_terminal("ok", "gachette"))
    page = ecran.page
    ecran.retenir("terminal_ouvrir")
    page.locator("#ouvrir-terminal").focus()
    page.keyboard.press("Enter")
    page.keyboard.press("Enter")
    attendre_appels(ecran, "terminal_ouvrir", 1)
    expect(page.locator("#ouvrir-terminal")).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#raison-terminal")).to_have_text("ouverture…")
    page.wait_for_timeout(200)
    ecran.relacher()
    expect(xterm(ecran, "gachette")).not_to_have_class(re.compile(r"\bcache\b"))
    assert len(ecran.appels("terminal_ouvrir")) == 1


def test_la_fin_garde_la_sortie_lisible_jusqu_a_fermer(ecran: Ecran) -> None:
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    ecran.sortir("gachette", "dernier mot\r\n")
    attendre_sortie(ecran, "gachette", "dernier mot")
    ecran.sortir("gachette", "")
    emettre(ecran, avec_terminal("ok", "gachette", "shell_en_echec"))
    ouvrir = page.get_by_role("button", name="Ouvrir le terminal de gachette")
    expect(ouvrir).to_be_focused()
    expect(xterm(ecran, "gachette")).to_be_visible()
    assert "dernier mot" in ecran.ecrit("gachette")
    message = TERMINAUX["shell_en_echec"]["message"]
    expect(page.locator("#titre-terminal")).to_have_text(f"terminal · gachette · {message}")
    # Une sortie finie se replie et se déplie comme une vivante (q019).
    expect(page.locator("#replier")).to_be_visible()
    # La sortie finie ne prend plus de frappes ; « Fermer » la retire sans confirmation.
    assert xterm(ecran, "gachette").evaluate("e => e.xterm.options.disableStdin")
    page.get_by_role("button", name="Fermer").click()
    expect(page.locator(".ecran-terminal")).to_have_count(0)
    expect(ouvrir).to_be_focused()
    assert ecran.appels("terminal_fermer") == []


def test_une_sortie_tardive_de_l_ancienne_ouverture_n_atteint_pas_la_nouvelle(ecran: Ecran) -> None:
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    ecran.sortir("gachette", "")
    emettre(ecran, *pieces)
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    attendre_appels(ecran, "terminal_ouvrir", 2)
    expect(xterm(ecran, "gachette")).not_to_have_class(re.compile(r"\bcache\b"))
    ecran.sortir("gachette", "neuf\r\n")
    ecran.sortir("gachette", "tardif\r\n", rang=0)
    attendre_sortie(ecran, "gachette", "neuf")
    # La sortie tardive n'est ni écrite ni acquittée : son acquit compterait contre la nouvelle.
    ecran.page.wait_for_timeout(200)
    assert ecran.appels("terminal_lu") == [{"nom": "gachette", "octets": len("neuf\r\n")}]
    assert "tardif" not in ecran.ecrit("gachette")


def test_un_lien_osc_8_clique_n_ouvre_rien(ecran: Ecran) -> None:
    ecran.page.add_init_script(
        "window.__ouverts = []; window.open = (...a) => { window.__ouverts.push(a); return null; };"
        " window.confirm = () => true;"
    )
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    ecran.sortir("gachette", "\x1b]8;;https://exemple.invalid/\x07lien-osc-huit\x1b]8;;\x07\r\n")
    attendre_sortie(ecran, "gachette", "lien-osc-huit")
    ecran_xterm = xterm(ecran, "gachette").locator(".xterm-screen")
    boite = ecran_xterm.bounding_box()
    assert boite
    cellule = boite["height"] / 15
    page.mouse.move(boite["x"] + 2 * cellule, boite["y"] + cellule / 2)
    page.mouse.move(boite["x"] + 3 * cellule, boite["y"] + cellule / 2)
    page.mouse.click(boite["x"] + 3 * cellule, boite["y"] + cellule / 2)
    page.wait_for_timeout(200)
    assert page.evaluate("window.__ouverts") == []
    assert page.url.endswith("/index.html")


def test_glisser_la_barre_envoie_une_taille_replier_n_en_envoie_pas(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    [ouverture] = ecran.appels("terminal_ouvrir")
    cellule = xterm(ecran, "gachette").locator(".xterm-screen").bounding_box()["height"] / 15
    barre = page.locator("#barre").bounding_box()
    assert barre
    x, y = barre["x"] + barre["width"] / 2, barre["y"] + barre["height"] / 2
    fond = "b => getComputedStyle(b).backgroundColor"
    transparent = "rgba(0, 0, 0, 0)"
    assert page.locator("#barre").evaluate(fond) == transparent
    page.mouse.move(x, y)
    # Survolée, la barre se marque.
    assert page.locator("#barre").evaluate(fond) != transparent
    page.mouse.down()
    page.mouse.move(x, y - 3 * cellule, steps=4)
    page.mouse.up()
    tailles = attendre_appels(ecran, "terminal_taille", 1)
    assert tailles[-1] == {"nom": "gachette", "colonnes": ouverture["colonnes"], "lignes": 18}
    # Replié, même la fenêtre changée puis remise, le PTY garde sa taille.
    page.get_by_role("button", name="Replier").click()
    expect(page.locator(".corps-terminal")).to_have_css("height", "0px")
    page.set_viewport_size({"width": 1300, "height": 900})
    page.set_viewport_size({"width": 1440, "height": 900})
    page.get_by_role("button", name="Déplier").click()
    page.wait_for_timeout(200)
    assert ecran.appels("terminal_taille") == tailles
    # Glissée au plus bas, la barre s'arrête à 6 lignes ; au plus haut, à 160 px de vue 3D.
    barre = page.locator("#barre").bounding_box()
    page.mouse.move(x, barre["y"] + 4)
    page.mouse.down()
    page.mouse.move(x, 899, steps=4)
    page.mouse.up()
    assert attendre_appels(ecran, "terminal_taille", 2)[-1]["lignes"] == 6
    barre = page.locator("#barre").bounding_box()
    page.mouse.move(x, barre["y"] + 4)
    page.mouse.down()
    page.mouse.move(x, 1, steps=4)
    page.mouse.up()
    attendre_appels(ecran, "terminal_taille", 3)
    assert page.locator("#zone-3d").bounding_box()["height"] >= 160


def test_a_1100_par_480_le_terminal_s_ouvre_replie(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1100, "height": 480})
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    emettre(ecran, avec_terminal("ok", "gachette", "agy"))
    deplier = page.get_by_role("button", name="Déplier")
    expect(deplier).to_be_visible()
    expect(page.locator(".corps-terminal")).to_have_css("height", "0px")
    [ouverture] = ecran.appels("terminal_ouvrir")
    assert ouverture["lignes"] >= 6
    assert page.evaluate("document.documentElement.scrollHeight") == 480
    deplier.click()
    expect(page.get_by_role("button", name="Replier")).to_be_visible()
    assert page.locator("#zone-3d").bounding_box()["height"] >= 160
    assert xterm(ecran, "gachette").evaluate("e => e.xterm.rows") >= 6
    assert page.evaluate("document.documentElement.scrollHeight") == 480


def ouvrir_avec_reglages(ecran: Ecran, *pieces: dict[str, Any], hauteur: int, replie: bool) -> None:
    """Ouvre l'Établi sur `pieces`, la première affichée, avec la hauteur et le repli notés."""
    reponses = reponses_par_defaut()
    reponses["atelier"] = {**atelier(), "pieces": list(pieces)}
    reponses["preferences"] = {
        **PREFERENCES["fichier_absent"],
        "derniere_piece": pieces[0]["nom"],
        "hauteur_terminal": hauteur,
        "terminal_replie": replie,
    }
    ecran.ouvrir(reponses)


def reglages_notes(ecran: Ecran) -> list[tuple[int, bool]]:
    """Hauteur et repli de chaque `noter_preferences`, dans l'ordre."""
    return [
        (n["preferences"]["hauteur_terminal"], n["preferences"]["terminal_replie"])
        for n in ecran.appels("noter_preferences")
    ]


def test_la_hauteur_et_le_repli_notes_se_relisent_et_se_notent_au_choix(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    reponses = reponses_par_defaut()
    reponses["atelier"] = {**atelier(), "pieces": [avec_terminal("ok", "ok")]}
    reponses["preferences"] = PREFERENCES["terminal_note"]
    ecran.ouvrir(reponses)
    page = ecran.page
    page.get_by_role("button", name="Ouvrir le terminal de ok").click()
    emettre(ecran, avec_terminal("ok", "ok", "agy"))
    # Relus : replié comme noté, ouvert à la hauteur notée.
    expect(page.get_by_role("button", name="Déplier")).to_be_visible()
    assert ecran.appels("terminal_ouvrir")[0]["lignes"] == 20
    assert ecran.appels("noter_preferences") == []
    page.get_by_role("button", name="Déplier").click()
    expect(page.get_by_role("button", name="Replier")).to_be_visible()
    assert xterm(ecran, "ok").evaluate("e => e.xterm.rows") == 20
    assert ecran.appels("noter_preferences") == [
        {
            "preferences": {
                "derniere_piece": "ok",
                "vues_depliees": True,
                "hauteur_terminal": 20,
                "terminal_replie": False,
                "lots_deplies": [],
                "mode_lot_3d": "plateau",
            }
        }
    ]
    # Glissée de trois lignes : une seule note, au lâcher.
    cellule = xterm(ecran, "ok").locator(".xterm-screen").bounding_box()["height"] / 20
    barre = page.locator("#barre").bounding_box()
    x, y = barre["x"] + barre["width"] / 2, barre["y"] + barre["height"] / 2
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x, y - 3 * cellule, steps=6)
    assert len(ecran.appels("noter_preferences")) == 1
    page.mouse.up()
    expect(page.locator("#barre")).to_have_attribute("aria-valuenow", "23")
    assert reglages_notes(ecran) == [(20, False), (23, False)]
    # Au clavier, la note attend la fin des pas.
    page.locator("#barre").focus()
    page.keyboard.press("ArrowDown")
    page.keyboard.press("ArrowDown")
    assert len(ecran.appels("noter_preferences")) == 2
    page.wait_for_timeout(400)
    assert reglages_notes(ecran) == [(20, False), (23, False), (21, False)]
    page.get_by_role("button", name="Replier").click()
    assert reglages_notes(ecran)[-1] == (21, True)


def test_a_1100_par_480_le_repli_impose_ne_reecrit_pas_le_choix(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1100, "height": 480})
    pieces = [avec_terminal("ok", "gachette"), avec_terminal("ok", "rafale")]
    ouvrir_avec_reglages(ecran, *pieces, hauteur=20, replie=False)
    page = ecran.page
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    emettre(ecran, avec_terminal("ok", "gachette", "agy"), pieces[1])
    expect(page.get_by_role("button", name="Déplier")).to_be_visible()
    expect(page.locator(".corps-terminal")).to_have_css("height", "0px")
    # Chaque note de la pièce ou des vues garde le choix, pas le repli imposé.
    page.locator('.ligne-piece[data-nom="rafale"]').click()
    page.locator('.ligne-piece[data-nom="gachette"]').click()
    page.get_by_role("button", name="+6 vues").click()
    expect(page.get_by_role("button", name="Déplier")).to_be_visible()
    assert reglages_notes(ecran) == [(20, False)] * 3
    # Agrandie, la fenêtre rend la hauteur choisie.
    page.set_viewport_size({"width": 1440, "height": 900})
    expect(page.get_by_role("button", name="Replier")).to_be_visible()
    page.wait_for_function("() => document.querySelector('.ecran-terminal').xterm.rows === 20")
    assert reglages_notes(ecran) == [(20, False)] * 3


def test_une_hauteur_notee_sous_6_lignes_vaut_6(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    ouvrir_avec_reglages(ecran, avec_terminal("ok", "gachette"), hauteur=3, replie=False)
    page = ecran.page
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    emettre(ecran, avec_terminal("ok", "gachette", "agy"))
    assert attendre_appels(ecran, "terminal_ouvrir", 1)[0]["lignes"] == 6
    expect(page.locator("#barre")).to_have_attribute("aria-valuenow", "6")
    assert ecran.appels("noter_preferences") == []


def test_le_reglage_sur_une_piece_disparue_se_note_avec_la_derniere_piece(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    disparue = avec_terminal("disparue_en_cours", "vieille", "agy", filiere=None, cotes=None, disparue=True)
    ouvrir_avec_reglages(ecran, avec_terminal("ok", "gachette"), disparue, hauteur=15, replie=False)
    page = ecran.page
    # ↑ sur la barre, puis la pièce disparue avant 300 ms : la hauteur se note quand même.
    page.locator('.ligne-piece[data-nom="vieille"]').click()
    expect(page.get_by_role("button", name="Replier")).to_be_visible()
    page.locator("#barre").focus()
    page.keyboard.press("ArrowUp")
    page.locator('.ligne-piece[data-nom="gachette"]').click()
    page.locator('.ligne-piece[data-nom="vieille"]').click()
    page.locator("#barre").focus()
    page.keyboard.press("ArrowUp")
    page.locator('.ligne-piece[data-nom="vieille"]').click()
    page.wait_for_timeout(400)
    page.get_by_role("button", name="Replier").click()
    notes = [n["preferences"] for n in ecran.appels("noter_preferences")]
    assert [(n["derniere_piece"], n["hauteur_terminal"], n["terminal_replie"]) for n in notes] == [
        ("gachette", 16, False),
        ("gachette", 17, False),
        ("gachette", 17, True),
    ]


def test_une_barre_lachee_sans_changer_de_ligne_garde_la_hauteur_choisie(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    ouvrir_avec_reglages(ecran, avec_terminal("ok", "gachette"), hauteur=200, replie=False)
    page = ecran.page
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    emettre(ecran, avec_terminal("ok", "gachette", "agy"))
    # Déplié de force : rogné à la fenêtre, la hauteur choisie reste 200.
    page.get_by_role("button", name="Déplier").click()
    expect(page.get_by_role("button", name="Replier")).to_be_visible()
    rangs = xterm(ecran, "gachette").evaluate("e => e.xterm.rows")
    assert 6 <= rangs < 200
    barre = page.locator("#barre").bounding_box()
    x, y = barre["x"] + barre["width"] / 2, barre["y"] + barre["height"] / 2
    for fin in (y - 1, y - 400):
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x, fin, steps=3)
        page.mouse.up()
    expect(page.get_by_role("button", name="Replier")).to_be_visible()
    assert xterm(ecran, "gachette").evaluate("e => e.xterm.rows") == rangs
    assert reglages_notes(ecran) == [(200, False)]
    # Un vrai pas d'une ligne se note.
    cellule = xterm(ecran, "gachette").locator(".xterm-screen").bounding_box()["height"] / rangs
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x, y + cellule, steps=3)
    page.mouse.up()
    assert reglages_notes(ecran) == [(200, False), (rangs - 1, False)]


def test_fermer_un_terminal_se_confirme_et_echap_annule(ecran: Ecran) -> None:
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    page.locator("#fermer-terminal").click()
    question = "Fermer le terminal de gachette ? agy s'arrête"
    expect(page.locator("#confirmation")).to_have_text(question)
    expect(page.locator("#annuler-terminal")).to_be_focused()
    # Le lecteur d'écran entend la question, puis la retrouve sur chaque bouton.
    expect(page.get_by_role("alert")).to_have_text(question)
    expect(page.locator("#annuler-terminal")).to_have_accessible_description(question)
    expect(page.locator("#confirmer-terminal")).to_have_accessible_description(question)
    # La question posée, Tab ne mène pas à l'xterm.
    assert xterm(ecran, "gachette").evaluate("e => e.inert")
    page.keyboard.press("Escape")
    expect(page.locator("#confirmation")).to_be_hidden()
    expect(page.locator("#fermer-terminal")).to_be_focused()
    assert ecran.appels("terminal_fermer") == []
    emettre(ecran, avec_terminal("ok", "gachette", "shell"))
    page.locator("#fermer-terminal").click()
    expect(page.locator("#confirmation")).to_have_text("Fermer le terminal de gachette ? le shell s'arrête")
    page.locator("#confirmer-terminal").click()
    assert attendre_appels(ecran, "terminal_fermer", 1) == [{"nom": "gachette"}]
    # Fermé à la demande : la fin retire la sortie, le bouton revient ; un affichage en retard qui
    # le dit encore vivant ne rouvre rien.
    ecran.sortir("gachette", "")
    emettre(ecran, avec_terminal("ok", "gachette", "shell"))
    page.wait_for_timeout(200)
    assert len(ecran.appels("terminal_ouvrir")) == 1
    emettre(ecran, *pieces)
    expect(page.locator(".ecran-terminal")).to_have_count(0)
    # « Fermer » qui avait le focus se cache : le focus passe au bouton revenu.
    expect(page.get_by_role("button", name="Ouvrir le terminal de gachette")).to_be_focused()


# État de référence → ce que montre la zone : bouton (absent, ouvrable, grisé avec sa raison),
# programme, message de l'en-tête.
ZONES = {
    "aucun": ("ouvrable", "", None),
    "ouverture": ("grisé", "", None),
    "agy": (None, "agy", None),
    "shell": (None, "shell", None),
    "agy_introuvable": (None, "shell", "message"),
    "path_non_lu": (None, "shell", "message"),
    "agy_non_lance": (None, "shell", "message"),
    "shell_sorti": ("ouvrable", "", None),
    "shell_en_echec": ("ouvrable", "", "message"),
    "autre_fenetre": ("grisé", "", None),
    "verrou_impossible": ("grisé", "", None),
    "piece_disparue": (None, "agy", "message"),
}


@pytest.mark.parametrize("cas", sorted(TERMINAUX))
def test_chaque_etat_du_terminal_se_dessine_tel_que_le_coeur_le_dit(ecran: Ecran, cas: str) -> None:
    assert sorted(ZONES) == sorted(TERMINAUX)
    terminal = TERMINAUX[cas]
    disparue = cas == "piece_disparue"
    champs = {"filiere": None, "cotes": None, "export": None, "disparue": True} if disparue else {}
    banc.ouvrir(ecran, avec_terminal("disparue_en_cours" if disparue else "ok", "gachette", cas, **champs))
    page = ecran.page
    bouton, programme, message = ZONES[cas]
    texte_message = page.locator("#message-terminal")
    if message:
        expect(texte_message).to_be_visible()
        expect(texte_message).to_contain_text(terminal["message"])
    else:
        expect(texte_message).to_be_hidden()
    ouvrir = page.locator("#ouvrir-terminal")
    if bouton is None:
        expect(ouvrir).to_be_hidden()
        expect(xterm(ecran, "gachette")).not_to_have_class(re.compile(r"\bcache\b"))
        expect(page.locator("#programme")).to_have_text(f" {programme}")
        expect(page.locator(".ligne-piece .pastille")).to_be_visible()
    else:
        expect(ouvrir).to_have_text("Ouvrir le terminal de gachette")
        grise = bouton == "grisé"
        expect(ouvrir).to_have_attribute("aria-disabled", str(grise).lower())
        raison = (terminal["message"] or "ouverture…") if grise else ""
        expect(page.locator("#raison-terminal")).to_have_text(raison)
        expect(page.locator(".ligne-piece .pastille")).to_be_hidden()
        ouvrir.dispatch_event("click")
        page.wait_for_timeout(100)
        assert len(ecran.appels("terminal_ouvrir")) == (0 if grise else 1)
    if disparue:
        expect(page.locator(".ligne-piece .disparue")).to_have_text(terminal["message"])
        # Le nom et la mention se lisent entiers, et l'infobulle redit la mention.
        for partie in (".nom", ".disparue"):
            assert page.locator(f".ligne-piece {partie}").evaluate("e => e.scrollWidth <= e.clientWidth")
        expect(page.locator(".ligne-piece")).to_have_attribute("title", f"gachette · {terminal['message']} · en cours")
        # Ce que le cœur dit d'une pièce disparue en plein run : Arrêter, pas Générer.
        expect(page.locator("#generer")).to_be_disabled()
        expect(page.locator("#arreter")).to_be_visible()
        expect(page.locator("#titre-terminal")).to_have_text(
            f"terminal · gachette agy · {terminal['message']}"
        )
        expect(page.locator("#fermer-terminal")).to_be_visible()


def test_le_message_du_terminal_est_pose_en_texte(ecran: Ecran) -> None:
    injecte = "<img src=x id=injecte> agy introuvable"
    terminal = {**TERMINAUX["agy_introuvable"], "message": injecte}
    banc.ouvrir(ecran, piece("ok", "gachette", terminal=terminal))
    page = ecran.page
    expect(page.locator("#message-terminal")).to_have_text(f" · {injecte}")
    assert page.locator("#injecte").count() == 0


def test_un_echec_du_chargement_d_xterm_se_dit_dans_la_zone(ecran: Ecran) -> None:
    ecran.page.route("**/xterm/xterm.mjs", lambda route: route.fulfill(status=404, body=""))
    banc.ouvrir(ecran, avec_terminal("ok", "gachette"), avec_terminal("ok", "rafale"))
    page = ecran.page
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    expect(page.locator("#alerte-terminal")).to_contain_text("✗ terminal indisponible")
    assert ecran.appels("terminal_ouvrir") == []
    # L'Établi continue.
    page.locator('.ligne-piece[data-nom="rafale"]').click()
    expect(page.locator("#nom-piece")).to_have_text("rafale")
    ecran.erreurs.clear()


def test_sans_webgl_le_terminal_ne_s_ouvre_pas_et_le_dit(ecran: Ecran) -> None:
    banc.ouvrir(ecran, avec_terminal("ok", "gachette"))
    page = ecran.page
    page.evaluate(
        """() => {
      const avant = HTMLCanvasElement.prototype.getContext;
      HTMLCanvasElement.prototype.getContext = function (type, ...reste) {
        return type === "webgl2" ? null : avant.call(this, type, ...reste);
      };
    }"""
    )
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    expect(page.locator("#alerte-terminal")).to_have_text("✗ terminal indisponible : rendu WebGL impossible")
    expect(page.locator("#alerte-terminal")).to_have_css("color", "rgb(239, 122, 114)")  # --echec
    expect(page.locator(".ecran-terminal")).to_have_count(0)
    assert ecran.appels("terminal_ouvrir") == []


def test_vingt_terminaux_fermes_laissent_son_contexte_a_la_vue_3d(ecran: Ecran) -> None:
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    # three.js restaure un contexte perdu : seules les pertes se comptent.
    toile = page.locator(".toile-3d")
    toile.evaluate("c => { window.pertes = 0; c.addEventListener('webglcontextlost', () => window.pertes++); }")
    for _ in range(20):
        ouvrir_le_terminal(ecran, *pieces, nom="gachette")
        page.locator("#fermer-terminal").click()
        page.locator("#confirmer-terminal").click()
        ecran.sortir("gachette", "")
        emettre(ecran, *pieces)
        expect(page.locator(".ecran-terminal")).to_have_count(0)
    assert page.evaluate("window.pertes") == 0


@pytest.mark.parametrize("reprise", [True, False])
def test_un_contexte_webgl_perdu_reprend_sinon_le_dit(ecran: Ecran, reprise: bool) -> None:
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    toiles = xterm(ecran, "gachette").locator("canvas").count()
    page.evaluate(
        """(reprise) => {
      const toiles = [...document.querySelectorAll(".ecran-terminal canvas")];
      for (const toile of toiles) toile.dataset.ancienne = "";
      const contexte = toiles.map((c) => c.getContext("webgl2")).find(Boolean);
      if (!reprise) {
        const avant = HTMLCanvasElement.prototype.getContext;
        HTMLCanvasElement.prototype.getContext = function (type, ...reste) {
          return type === "webgl2" ? null : avant.call(this, type, ...reste);
        };
      }
      contexte.getExtension("WEBGL_lose_context").loseContext();
    }""",
        reprise,
    )
    # L'addon attend 3 s une restauration avant de déclarer le contexte perdu.
    if reprise:
        page.wait_for_timeout(3500)
        expect(page.locator("#alerte-terminal")).to_be_hidden()
        expect(xterm(ecran, "gachette")).not_to_have_class(re.compile("sans-rendu"))
        assert xterm(ecran, "gachette").locator("canvas").count() == toiles
        # Un greffon neuf a posé sa propre toile.
        assert xterm(ecran, "gachette").locator("canvas:not([data-ancienne])").count() >= 1
    else:
        expect(page.locator("#alerte-terminal")).to_have_text(" · ✗ rendu WebGL perdu : sortie invisible", timeout=6000)
        expect(xterm(ecran, "gachette")).to_have_class(re.compile("sans-rendu"))
        expect(page.locator("#fermer-terminal")).to_be_visible()
        assert ecran.appels("terminal_fermer") == []


def test_une_ouverture_lente_ne_vole_pas_le_focus(ecran: Ecran) -> None:
    banc.ouvrir(ecran, avec_terminal("ok", "gachette"))
    page = ecran.page
    ecran.retenir("terminal_ouvrir")
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    attendre_appels(ecran, "terminal_ouvrir", 1)
    page.locator("#generer").focus()
    ecran.relacher()
    expect(xterm(ecran, "gachette")).not_to_have_class(re.compile(r"\bcache\b"))
    expect(page.locator("#generer")).to_be_focused()


def test_une_sortie_finie_repliee_se_deplie(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1100, "height": 480})
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    page.get_by_role("button", name="Ouvrir le terminal de gachette").click()
    emettre(ecran, avec_terminal("ok", "gachette", "agy"))
    # Replié d'office : le focus va sur « Déplier », pas sur un xterm invisible.
    expect(page.get_by_role("button", name="Déplier")).to_be_focused()
    ecran.sortir("gachette", "dernier mot\r\n")
    ecran.sortir("gachette", "")
    emettre(ecran, *pieces)
    page.get_by_role("button", name="Déplier").click()
    expect(page.get_by_role("button", name="Replier")).to_be_visible()
    attendre_sortie(ecran, "gachette", "dernier mot")


def test_un_terminal_qui_a_le_focus_retrecit_au_lieu_de_se_replier(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    pieces = [avec_terminal("ok", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    zone = xterm(ecran, "gachette")
    expect(zone.locator("textarea")).to_be_focused()
    page.set_viewport_size({"width": 1440, "height": 600})
    expect(page.get_by_role("button", name="Replier")).to_be_visible()
    page.wait_for_function("() => document.querySelector('.ecran-terminal').xterm.rows < 15")
    assert zone.evaluate("e => e.xterm.rows") >= 6
    expect(zone.locator("textarea")).to_be_focused()
    assert page.locator("#zone-3d").bounding_box()["height"] >= 160


def test_un_rattachement_en_echec_se_dit_et_se_ferme_quand_meme(ecran: Ecran) -> None:
    # Seul le greffon WebGL d'xterm.js se voit refuser son contexte, pas la vue 3D.
    ecran.page.add_init_script(
        """{
      const avant = HTMLCanvasElement.prototype.getContext;
      HTMLCanvasElement.prototype.getContext = function (type, ...reste) {
        const xterm = type === "webgl2" && new Error().stack.includes("addon-webgl");
        return xterm ? null : avant.call(this, type, ...reste);
      };
    }"""
    )
    banc.ouvrir(ecran, avec_terminal("ok", "gachette", "agy_introuvable"))
    page = ecran.page
    # Le message du cœur et l'échec local se lisent tous deux.
    expect(page.locator("#message-terminal")).to_have_text("agy introuvable via fish : voir docs/postes.md")
    expect(page.locator("#alerte-terminal")).to_have_text(" · ✗ terminal indisponible : rendu WebGL impossible")
    assert ecran.appels("terminal_ouvrir") == []
    page.locator("#fermer-terminal").click()
    expect(page.locator("#texte-confirmation")).to_have_text("Fermer le terminal de gachette ? le shell s'arrête")
    page.locator("#confirmer-terminal").click()
    attendre_appels(ecran, "terminal_fermer", 1)
    assert ecran.appels("terminal_fermer") == [{"nom": "gachette"}]


def test_un_rattachement_ne_relance_pas_un_terminal_fini_pendant_le_chargement(ecran: Ecran) -> None:
    page = ecran.page
    retenues: list[Any] = []
    page.route("**/xterm/xterm.mjs", lambda route: retenues.append(route))
    banc.ouvrir(ecran, avec_terminal("ok", "gachette", "shell"))
    while not retenues:
        page.wait_for_timeout(20)
    emettre(ecran, avec_terminal("ok", "gachette"))
    retenues[0].continue_()
    page.wait_for_timeout(300)
    assert ecran.appels("terminal_ouvrir") == []
    expect(page.get_by_role("button", name="Ouvrir le terminal de gachette")).to_be_visible()


def test_un_repli_impose_sous_6_lignes_donne_le_focus_a_deplier(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1440, "height": 900})
    pieces = [avec_terminal("echec", "gachette")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    expect(xterm(ecran, "gachette").locator("textarea")).to_be_focused()
    # La trace de l'ÉCHEC dépliée d'office ne laisse plus 6 lignes.
    page.set_viewport_size({"width": 1100, "height": 520})
    deplier = page.get_by_role("button", name="Déplier")
    expect(deplier).to_be_focused()
    expect(deplier).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#raison-replier")).to_have_text("replier la trace pour 6 lignes")


@pytest.mark.parametrize("fin_d_abord", [True, False])
def test_un_rattachement_sans_terminal_vivant_ne_laisse_rien(ecran: Ecran, fin_d_abord: bool) -> None:
    page = ecran.page
    retenues: list[Any] = []
    page.route("**/xterm/xterm.mjs", lambda route: retenues.append(route))
    banc.ouvrir(ecran, avec_terminal("ok", "gachette", "shell"))
    while not retenues:
        page.wait_for_timeout(20)
    ecran.retenir("terminal_ouvrir")
    retenues[0].continue_()
    attendre_appels(ecran, "terminal_ouvrir", 1)
    # Le cœur n'a plus de terminal vivant : le lot de fin arrive avant ou après la réponse.
    expect(xterm(ecran, "gachette")).to_have_count(1)
    if fin_d_abord:
        ecran.sortir("gachette", "")
        ecran.relacher()
    else:
        ecran.relacher()
        expect(xterm(ecran, "gachette")).not_to_have_class(re.compile(r"\bcache\b"))
        ecran.sortir("gachette", "")
    expect(page.locator(".ecran-terminal")).to_have_count(0)
    emettre(ecran, avec_terminal("ok", "gachette"))
    expect(page.get_by_role("button", name="Ouvrir le terminal de gachette")).to_be_visible()
    assert len(ecran.appels("terminal_ouvrir")) == 1


def test_une_sortie_finie_dont_la_piece_quitte_la_liste_se_retire(ecran: Ecran) -> None:
    pieces = [avec_terminal("ok", "gachette"), avec_terminal("ok", "rafale")]
    banc.ouvrir(ecran, *pieces)
    page = ecran.page
    ouvrir_le_terminal(ecran, *pieces, nom="gachette")
    ecran.sortir("gachette", "dernier mot\r\n")
    attendre_sortie(ecran, "gachette", "dernier mot")
    ecran.sortir("gachette", "")
    emettre(ecran, *pieces)
    expect(xterm(ecran, "gachette")).to_have_count(1)
    emettre(ecran, pieces[1])
    expect(page.locator(".ecran-terminal")).to_have_count(0)


def _lot_cadeau(*, bambu: bool = True, complet: bool = True, terminal_etat: str = "aucun") -> dict[str, Any]:
    socle = piece(
        "ok",
        "cadeau_didier/socle",
        export="cadeau_didier/socle/socle.step",
        affichage={"stl": "cadeau_didier/socle/socle.stl"},
    )
    boulon = piece(
        "ok" if complet else "echec",
        "cadeau_didier/boulon",
        export="cadeau_didier/boulon/boulon.step" if complet else None,
        affichage={"stl": "cadeau_didier/boulon/boulon.stl" if complet else None},
    )
    return banc.lot(
        "cadeau_didier",
        [boulon, socle],
        bambu=bambu,
        terminal=banc.TERMINAUX[terminal_etat],
    )


def test_un_lot_s_affiche_en_arbre_avec_panneau_droit_et_actions_de_lot(ecran: Ecran) -> None:
    lot_item = _lot_cadeau(bambu=True, complet=True)
    ouvrir(ecran, lot_item, piece("ok", "rafale"), bambu=True)
    page = ecran.page

    # Deux boutons frères, jamais imbriqués ; compteur visible replié, masqué déplié.
    assert page.locator(".item-lot button button").count() == 0
    bascule = page.locator('.item-lot[data-lot="cadeau_didier"] .bascule-lot')
    ligne_lot = page.locator('.ligne-piece[data-nom="cadeau_didier"]')
    expect(bascule).to_have_attribute("tabindex", "-1")
    expect(bascule).to_have_attribute("aria-expanded", "false")
    expect(bascule).to_have_attribute("aria-controls", "sous-cadeau_didier")
    expect(ligne_lot.locator(".compte-lot")).to_have_text("(2)")
    expect(page.locator("#sous-cadeau_didier")).to_be_hidden()

    # En-tête, boutons et panneau droit du lot.
    expect(page.locator("#nom-piece")).to_have_text("cadeau_didier")
    expect(page.locator("#filiere")).to_have_text("· lot · 2 pièces")
    expect(page.locator("#generer")).to_have_text("Générer le lot")
    expect(page.locator("#bambu")).to_have_text("Bambu Studio (2)")
    expect(page.locator("#bambu")).to_have_attribute("aria-disabled", "false")
    expect(page.locator("#pieces-lot")).to_be_visible()
    expect(page.locator("#titre-pieces-lot")).to_have_text("Pièces du lot (2)")
    expect(page.locator("#vues")).to_be_hidden()
    expect(page.locator(".cotes")).to_be_hidden()

    # Actions Générer le lot et Bambu Studio (2).
    page.locator("#generer").click()
    assert ecran.appels("generer") == [{"nom": "cadeau_didier"}]
    page.locator("#bambu").click()
    assert ecran.appels("ouvrir_bambu") == [{"nom": "cadeau_didier"}]

    # Cliquer le chevron déplie ; cliquer la ligne du lot ne le replie pas.
    bascule.click()
    expect(page.locator("#sous-cadeau_didier")).to_be_visible()
    expect(ligne_lot.locator(".compte-lot")).to_be_hidden()
    ligne_lot.click()
    expect(page.locator("#sous-cadeau_didier")).to_be_visible()

    # Panneau droit : dimensions/volume formatées en .chiffres et focus préservé au rafraîchissement.
    ligne_socle = page.locator('.ligne-piece-lot[data-nom="cadeau_didier/socle"]')
    expect(ligne_socle.locator(".meta-piece-lot.chiffres")).to_have_text("20 × 10 × 10 mm · 2.0 cm³")
    ligne_socle.focus()
    en_cours = banc.lot(
        "cadeau_didier",
        [
            piece("en_cours", "cadeau_didier/boulon"),
            piece("ok", "cadeau_didier/socle", export="cadeau_didier/socle/socle.step"),
        ],
        bambu=True,
    )
    ecran.emettre({**atelier(bambu=True), "pieces": [en_cours]})
    expect(ligne_socle).to_be_focused()
    expect(page.locator("#generer")).to_have_text("Relancer le lot")
    expect(page.locator("#arreter")).to_be_visible()
    page.locator("#arreter").click()
    assert ecran.appels("arreter") == [{"nom": "cadeau_didier"}]

    # Replier puis cliquer une sous-pièce dans le panneau droit l'ouvre et déplie le lot parent.
    bascule.click()
    expect(page.locator("#sous-cadeau_didier")).to_be_hidden()
    ecran.emettre({**atelier(bambu=True), "pieces": [lot_item]})
    page.locator('.ligne-piece-lot[data-nom="cadeau_didier/boulon"]').click()
    expect(page.locator("#nom-piece")).to_have_text("cadeau_didier / boulon")
    expect(page.locator("#filiere")).to_have_text("· build123d")
    expect(page.locator("#sous-cadeau_didier")).to_be_visible()
    expect(ligne_lot.locator(".compte-lot")).to_be_hidden()
    expect(page.locator("#vues")).to_be_visible()
    expect(page.locator(".cotes")).to_be_visible()

    # Lot incomplet : Bambu Studio grisé avec sa raison, clic sans effet.
    incomplet = _lot_cadeau(bambu=True, complet=False)
    ecran.emettre({**atelier(bambu=True), "pieces": [incomplet]})
    ligne_lot.click()
    expect(page.locator("#bambu")).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#bambu")).to_have_attribute("title", "1/2 pièce sans export")
    page.locator("#bambu").click(force=True)
    assert len(ecran.appels("ouvrir_bambu")) == 1
    expect(page.locator('.ligne-piece-lot[data-nom="cadeau_didier/boulon"] .meta-piece-lot')).to_contain_text(
        "ÉCHEC"
    )


def test_terminal_partage_par_cle_terminal_entre_lot_et_sous_pieces(ecran: Ecran) -> None:
    # Transition vivante Ebauche -> Hybride -> Lot sans recréation du PTY ni perte de sortie.
    brouillon = banc.ebauche("cadeau_didier")
    banc.ouvrir(ecran, brouillon)
    page = ecran.page

    page.get_by_role("button", name="Ouvrir le terminal de cadeau_didier").click()
    attendre_appels(ecran, "terminal_ouvrir", 1)
    assert ecran.appels("terminal_ouvrir")[0]["nom"] == "cadeau_didier"
    emettre(ecran, banc.ebauche("cadeau_didier", terminal=banc.TERMINAUX["agy"]))
    ecran.sortir("cadeau_didier", "session partagee\r\n")
    attendre_sortie(ecran, "cadeau_didier", "session partagee")

    # Passage transitoire en Hybride : le même terminal reste vivant et lisible.
    emettre(ecran, banc.hybride("cadeau_didier", terminal=banc.TERMINAUX["agy"]))
    expect(page.locator("#nom-terminal")).to_have_text("terminal · cadeau_didier")
    assert ecran.ecrit("cadeau_didier") == "session partagee"
    assert len(ecran.appels("terminal_ouvrir")) == 1

    # Puis évolution en Lot : même instance xterm, pastille sur le parent seul.
    lot_agy = _lot_cadeau(bambu=True, complet=True, terminal_etat="agy")
    emettre(ecran, lot_agy)
    page.locator('.item-lot[data-lot="cadeau_didier"] .bascule-lot').click()
    expect(page.locator('.ligne-piece[data-nom="cadeau_didier"] .pastille')).to_be_visible()
    expect(page.locator('.ligne-piece[data-nom="cadeau_didier/boulon"] .pastille')).to_be_hidden()

    # Naviguer sur une sous-pièce garde la même instance xterm et la même clé IPC.
    page.locator('.ligne-piece[data-nom="cadeau_didier/boulon"]').click()
    expect(page.locator("#nom-terminal")).to_have_text("terminal · cadeau_didier")
    expect(xterm(ecran, "cadeau_didier")).to_have_count(1)
    expect(xterm(ecran, "cadeau_didier")).not_to_have_class(re.compile(r"\bcache\b"))
    assert ecran.ecrit("cadeau_didier") == "session partagee"
    assert len(ecran.appels("terminal_ouvrir")) == 1

    # Ouverture initiale depuis une sous-pièce avec `cle_terminal` personnalisée : l'IPC suit `cle_terminal`.
    lot_custom = _lot_cadeau(bambu=True, complet=True, terminal_etat="aucun")
    lot_custom = {
        **lot_custom,
        "cle_terminal": "cle_rust",
        "pieces": [{**s, "cle_terminal": "cle_rust"} for s in lot_custom["pieces"]],
    }
    emettre(ecran, lot_custom)
    page.locator('.ligne-piece[data-nom="cadeau_didier/boulon"]').click()
    page.get_by_role("button", name="Ouvrir le terminal de cle_rust").click()
    attendre_appels(ecran, "terminal_ouvrir", 2)
    assert ecran.appels("terminal_ouvrir")[1]["nom"] == "cle_rust"


def test_ebauche_montre_etat_vide_contextuel_et_bouton_terminal(ecran: Ecran) -> None:
    brouillon = banc.ebauche("support_neuf")
    ouvrir(ecran, brouillon, bambu=True)
    page = ecran.page

    expect(page.locator("#filiere")).to_have_text("· ébauche")
    expect(page.locator("#generer")).to_be_disabled()
    expect(page.locator("#bambu")).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#bambu")).to_have_attribute("title", "ébauche sans export")
    expect(page.locator("#vues")).to_be_hidden()
    expect(page.locator(".cotes")).to_be_hidden()
    expect(page.locator(".texte-3d")).to_have_text(
        "En conception — ouvrir le terminal agy pour choisir la filière et créer la pièce ou le lot"
    )
    bouton_term = page.locator("#ouvrir-terminal-3d")
    expect(bouton_term).to_be_visible()
    expect(bouton_term).to_have_class(re.compile(r"\bbouton\b"))
    expect(bouton_term).not_to_have_class(re.compile(r"\baction\b"))

    # Cliquer le bouton ouvre le terminal de l'ébauche et y transfère le focus.
    bouton_term.focus()
    bouton_term.click()
    attendre_appels(ecran, "terminal_ouvrir", 1)
    assert ecran.appels("terminal_ouvrir")[0]["nom"] == "support_neuf"
    expect(xterm(ecran, "support_neuf").locator("textarea")).to_be_focused()

    # Terminal ouvert : message contextuel sans bouton redondant.
    emettre(ecran, banc.ebauche("support_neuf", terminal=banc.TERMINAUX["agy"]))
    expect(page.locator(".texte-3d")).to_have_text(
        "En conception — décrire la pièce ou le lot dans le terminal agy ci-dessous"
    )
    expect(bouton_term).to_be_hidden()

    # Ouverture en cours : bouton grisé « ouverture… » et clic sans effet.
    ecran.sortir("support_neuf", "")
    emettre(ecran, banc.ebauche("support_neuf", terminal=banc.TERMINAUX["ouverture"]))
    expect(bouton_term).to_be_visible()
    expect(bouton_term).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#raison-terminal-3d")).to_have_text("ouverture…")
    bouton_term.click(force=True)
    assert len(ecran.appels("terminal_ouvrir")) == 1

    # Autre fenêtre : bouton grisé avec raison exacte et clic sans effet.
    autre_fenetre = banc.TERMINAUX["autre_fenetre"]
    emettre(ecran, banc.ebauche("support_neuf", terminal=autre_fenetre))
    expect(bouton_term).to_be_visible()
    expect(bouton_term).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#raison-terminal-3d")).to_have_text(autre_fenetre["message"])
    bouton_term.click(force=True)
    assert len(ecran.appels("terminal_ouvrir")) == 1


def test_hybride_affiche_erreur_usage_et_garde_terminal_accessible(ecran: Ecran) -> None:
    conflit = banc.hybride("boite_mixte")
    ouvrir(ecran, conflit, bambu=True)
    page = ecran.page

    expect(page.locator("#filiere")).to_have_text("· hybride")
    assert ligne(ecran) == "✗ erreur d'usage · dossier hybride"
    expect(page.locator("#generer")).to_be_disabled()
    expect(page.locator("#bambu")).to_have_attribute("aria-disabled", "true")
    expect(page.locator("#bambu")).to_have_attribute("title", "dossier hybride")
    expect(page.locator(".texte-3d")).to_contain_text("dossier hybride")
    expect(page.locator("#texte-colonne")).to_contain_text("dossier hybride")
    assert not page.locator("#trace").evaluate("el => el.open")
    expect(page.get_by_role("button", name="Ouvrir le terminal de boite_mixte")).to_be_visible()


def test_contraste_et_densite_lot_a_1100_par_480(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1100, "height": 480})
    nom_long = "cadeau_didier_tres_long_nom_de_lot_tronque"
    lot_long = banc.lot(
        nom_long,
        [
            piece("ok", f"{nom_long}/socle", affichage={"stl": "exemple/exemple.stl"}),
            piece("ok", f"{nom_long}/boulon", affichage={"stl": "exemple/exemple.stl"}),
        ],
        bambu=True,
    )
    ouvrir(ecran, lot_long, bambu=True)
    page = ecran.page
    expect(page.locator("#mode-lot-3d")).to_be_visible()

    # Troncature dans 190 px sans débordement horizontal de la page.
    assert page.evaluate("document.documentElement.scrollWidth") == 1100
    nom_el = page.locator(f'.ligne-piece[data-nom="{nom_long}"] .nom')
    expect(nom_el).to_have_attribute("title", nom_long)
    assert nom_el.evaluate("e => e.scrollWidth > e.clientWidth")

    # Segment actif sur --bordure/--texte non écrasé au survol, contraste >= 6:1.
    plateau = page.locator("#mode-plateau")
    origine = page.locator("#mode-origine")
    fond_actif_avant = plateau.evaluate("e => getComputedStyle(e).backgroundColor")
    plateau.hover()
    assert plateau.evaluate("e => getComputedStyle(e).backgroundColor") == fond_actif_avant
    for bouton in (plateau, origine):
        texte_c = bouton.evaluate("e => getComputedStyle(e).color")
        fond_c = bouton.evaluate(
            """(el) => {
              for (let n = el; n; n = n.parentElement) {
                const c = getComputedStyle(n).backgroundColor;
                if (c !== "rgba(0, 0, 0, 0)" && c !== "transparent") return c;
              }
              return getComputedStyle(document.body).backgroundColor;
            }"""
        )
        assert contraste(texte_c, fond_c) >= SEUIL_DE_CONTRASTE, (texte_c, fond_c)
