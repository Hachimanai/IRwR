"""Vue 3D et vues PNG : caméra de départ tirée de l'état, « recadrer »,
repli WebGL, mémoire des rendus, « +6 vues » et vue en grand."""

import io
import math
import re
from typing import Any
from urllib.parse import quote

import pytest
import banc
from banc import (
    AFFICHAGES,
    SORTIE,
    Ecran,
    ebauche,
    emettre,
    ouvrir,
    pave,
    piece,
    png,
    schema,
)
from PIL import Image
from playwright.sync_api import Page, Route, expect

ZONE = ".contenu-3d"
SECONDAIRES = [
    "iso_avant_gauche",
    "iso_arriere_droite",
    "iso_arriere_gauche",
    "dessous",
    "arriere",
    "gauche",
]
# Un angle de départ qui n'est pas celui d'atelier/rendu.py : la 3D doit suivre l'état.
AUTRE_ISO = [[2.0, -1.0, 0.5], [0.0, 0.0, 1.0]]


def stl(nom: str = "exemple/exemple.stl", jeton: str = AFFICHAGES["ok"]["jeton"]) -> str:
    """Adresse du STL que charge la vue 3D, marquée par le jeton de son run."""
    return f"http://asset.localhost/{quote(f'{SORTIE}/{nom}', safe='')}?jeton={quote(jeton, safe='')}"


def charge(page: Page, adresse: str) -> None:
    expect(page.locator(ZONE)).to_have_attribute("data-chargee", adresse)


def camera(page: Page) -> dict[str, Any]:
    return page.evaluate("import('./vue3d.js').then((m) => m.camera())")


def unitaire(v: list[float]) -> list[float]:
    n = math.sqrt(sum(c * c for c in v))
    return [c / n for c in v]


def proche(a: list[float], b: list[float], tolerance: float = 1e-6) -> bool:
    return all(abs(x - y) <= tolerance for x, y in zip(a, b, strict=True))


def tourner(page: Page, dx: int = 120, dy: int = 40) -> None:
    """Fait tourner la caméra d'un glisser de la souris sur la vue 3D."""
    boite = page.locator(".toile-3d").bounding_box()
    assert boite
    x, y = boite["x"] + boite["width"] / 2, boite["y"] + boite["height"] / 2
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x + dx / 2, y + dy / 2)
    page.mouse.move(x + dx, y + dy)
    page.mouse.up()


def test_la_camera_de_depart_suit_l_iso_de_l_etat(ecran: Ecran) -> None:
    vues = {**AFFICHAGES["ok"]["vues"], "iso_avant_droite": AUTRE_ISO}
    ouvrir(ecran, piece("ok", "ok", affichage={"vues": vues}))
    page = ecran.page
    charge(page, stl())
    vu = camera(page)
    assert proche(vu["direction"], unitaire(AUTRE_ISO[0])), vu
    assert proche(vu["haut"], AUTRE_ISO[1]), vu
    # Cadrée sur la pièce : la cible est le centre du pavé de 20 × 10 × 10 mm.
    assert proche(vu["cible"], [10, 5, 5]), vu
    expect(page.get_by_role("region", name="vue 3D").locator("canvas")).to_be_visible()


def test_la_camera_de_depart_est_celle_de_l_iso_avant_droite_du_rendu(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    charge(ecran.page, stl())
    direction, haut = AFFICHAGES["ok"]["vues"]["iso_avant_droite"]
    vu = camera(ecran.page)
    assert proche(vu["direction"], unitaire(direction)), vu
    assert proche(vu["haut"], haut), vu


def test_la_camera_reste_au_rechargement_de_la_meme_piece(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    charge(page, stl())
    depart = camera(page)
    tourner(page)
    page.locator(".toile-3d").hover()
    page.mouse.wheel(0, -300)
    bougee = camera(page)
    assert not proche(bougee["direction"], depart["direction"], 1e-3)
    assert bougee["zoom"] != depart["zoom"]

    # Un run : la 3D garde son STL et sa caméra, puis le nouveau rendu se charge à sa place.
    emettre(ecran, piece("en_cours", "ok"))
    expect(page.locator("#ligne-etat")).to_have_attribute("data-etat", "en cours")
    assert proche(camera(page)["direction"], bougee["direction"])
    nouvelle = "nouveau-run"
    emettre(ecran, piece("ok", "ok", affichage={"jeton": nouvelle}))
    charge(page, stl(jeton=nouvelle))
    apres = camera(page)
    assert proche(apres["direction"], bougee["direction"]), (apres, bougee)
    assert apres["zoom"] == bougee["zoom"]


def test_le_stl_ne_se_relit_qu_a_un_nouveau_rendu(ecran: Ecran) -> None:
    lus: list[str] = []
    ecran.page.on("request", lambda r: lus.append(r.url) if ".stl" in r.url else None)
    ouvrir(ecran, piece("ok", "ok"), piece("echec", "autre"))
    page = ecran.page
    charge(page, stl())
    # Un événement sans nouveau rendu de la pièce affichée ne relit pas le STL.
    emettre(ecran, piece("ok", "ok"), piece("en_cours", "autre"))
    expect(page.get_by_role("button", name="autre en cours")).to_be_visible()
    emettre(ecran, piece("ok", "ok"), piece("echec", "autre"))
    expect(page.get_by_role("button", name="autre ÉCHEC")).to_be_visible()
    assert lus == [stl()]


def test_la_camera_revient_au_depart_au_changement_de_piece(ecran: Ecran) -> None:
    # Les deux pièces montrent le même STL : seul le changement de pièce remet la caméra.
    vues = {**AFFICHAGES["ok"]["vues"], "iso_avant_droite": AUTRE_ISO}
    ouvrir(ecran, piece("ok", "ok"), piece("perime", "autre", affichage={"vues": vues}))
    page = ecran.page
    charge(page, stl())
    tourner(page)
    page.get_by_role("button", name="autre périmé").click()
    charge(page, stl())
    assert proche(camera(page)["direction"], unitaire(AUTRE_ISO[0])), camera(page)
    tourner(page)
    page.get_by_role("button", name="ok OK").click()
    charge(page, stl())
    direction = AFFICHAGES["ok"]["vues"]["iso_avant_droite"][0]
    assert proche(camera(page)["direction"], unitaire(direction)), camera(page)


def test_recadrer_et_le_double_clic_reviennent_au_depart(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    charge(page, stl())
    depart = camera(page)
    tourner(page)
    page.mouse.wheel(0, -300)
    assert not proche(camera(page)["direction"], depart["direction"], 1e-3)
    page.get_by_role("button", name="recadrer").click()
    recadree = camera(page)
    assert proche(recadree["direction"], depart["direction"]), recadree
    assert proche(recadree["cible"], depart["cible"]), recadree
    assert recadree["zoom"] == depart["zoom"]
    tourner(page)
    page.locator(".toile-3d").dblclick()
    assert proche(camera(page)["direction"], depart["direction"])


def test_la_piece_se_dessine_sur_le_plateau(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    charge(page, stl())
    # La pièce, grise, occupe le centre de la vue ; le fond de la zone n'est pas uniforme.
    image = page.locator(".toile-3d").screenshot()
    vue = Image.open(io.BytesIO(image)).convert("RGB")
    largeur, hauteur = vue.size
    rouge, vert, bleu = vue.getpixel((largeur // 2, hauteur // 2))
    assert min(rouge, vert, bleu) > 60, (rouge, vert, bleu)
    couleurs = vue.resize((32, 32)).getcolors(1024)
    assert couleurs and len(couleurs) > 3


def test_sans_webgl_ni_toile_ni_recadrer(ecran: Ecran) -> None:
    ecran.page.add_init_script("HTMLCanvasElement.prototype.getContext = () => null;")
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    assert page.locator(".toile-3d").count() == 0
    expect(page.get_by_role("button", name="recadrer")).to_be_hidden()
    expect(page.locator(".repli-iso")).to_be_visible()


def test_un_stl_absent_dit_de_regenerer(ecran: Ecran) -> None:
    ouvrir(ecran, piece("echec", "echec"))
    page = ecran.page
    expect(page.locator(".texte-3d")).to_have_text("pas de STL : régénérer")
    expect(page.get_by_role("button", name="recadrer")).to_be_hidden()
    assert page.locator(f"{ZONE}[data-chargee]").count() == 0


def suivre_la_memoire(page: Page) -> list[str]:
    """Adresses des PNG que l'écran a relus pour sa mémoire, au fil de la page."""
    gardes: list[str] = []
    page.on(
        "requestfinished",
        lambda r: gardes.append(r.url) if r.resource_type == "fetch" and ".png" in r.url else None,
    )
    return gardes


def attendre_la_memoire(page: Page, gardes: list[str], combien: int, fin: str = "") -> None:
    """Attend, 2 s au plus, que `combien` PNG d'adresse finie par `fin` soient passés en mémoire."""
    for _ in range(200):
        if sum(adresse.endswith(fin) for adresse in gardes) >= combien:
            return
        page.wait_for_timeout(10)


def vignettes(page: Page) -> list[str]:
    return page.locator(".vignette:visible").evaluate_all("(f) => f.map((e) => e.dataset.vue)")


def test_plus_six_vues_deplie_et_se_memorise(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    assert vignettes(page) == ["dessus", "face", "droite", "iso_avant_droite"]
    plus = page.get_by_role("button", name="+6 vues")
    expect(plus).to_have_attribute("aria-expanded", "false")
    plus.click()
    assert vignettes(page)[4:] == SECONDAIRES
    moins = page.get_by_role("button", name="−6 vues")
    expect(moins).to_have_attribute("aria-expanded", "true")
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
    moins.click()
    assert len(vignettes(page)) == 4
    assert ecran.appels("noter_preferences")[-1] == {
        "preferences": {
            "derniere_piece": "ok",
            "vues_depliees": False,
            "hauteur_terminal": 15,
            "terminal_replie": False,
            "lots_deplies": [],
            "mode_lot_3d": "plateau",
        }
    }


def test_le_depli_note_se_rouvre_deplie(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"), depliees=True)
    assert vignettes(ecran.page)[4:] == SECONDAIRES
    expect(ecran.page.get_by_role("button", name="−6 vues")).to_be_visible()


def test_sans_png_pas_de_depli(ecran: Ecran) -> None:
    ouvrir(ecran, piece("jamais", "jamais"), depliees=True)
    assert vignettes(ecran.page) == []
    expect(ecran.page.locator("#plus-de-vues")).to_be_hidden()


@pytest.mark.parametrize(("largeur", "hauteur"), [(1440, 540), (1100, 480)])
def test_une_vue_s_ouvre_en_grand_a_sa_taille_reelle(
    ecran: Ecran, largeur: int, hauteur: int
) -> None:
    ecran.page.set_viewport_size({"width": largeur, "height": hauteur})
    ecran.sortie["exemple/dessus.png"] = png(1500, 459)
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    charge(page, stl())
    tourner(page)
    tournee = camera(page)
    page.get_by_role("button", name="vue dessus").click()
    cadre = page.get_by_role("group", name="vue en grand")
    grande = cadre.get_by_role("img", name="vue dessus")
    expect(grande).to_be_visible()
    assert cadre.evaluate("(c) => c.closest('#zone-3d') !== null")
    assert grande.evaluate("(i) => [i.naturalWidth, i.naturalHeight]") == [1500, 459]
    boite = grande.bounding_box()
    assert boite and (round(boite["width"]), round(boite["height"])) == (1500, 459)
    # La zone défile : la page ne déborde pas de la fenêtre.
    assert page.evaluate("document.documentElement.scrollWidth") == largeur
    assert page.evaluate("document.documentElement.scrollHeight") == hauteur
    retour = page.get_by_role("button", name="← 3D")
    expect(retour).to_be_focused()
    expect(page.locator(".legende-grand")).to_have_text("dessus")
    expect(page.get_by_role("button", name="recadrer")).to_be_hidden()

    page.keyboard.press("Escape")
    expect(grande).to_be_hidden()
    expect(page.get_by_role("button", name="vue dessus")).to_be_focused()
    expect(page.get_by_role("button", name="recadrer")).to_be_visible()
    # La 3D revient telle qu'on l'avait laissée.
    assert proche(camera(page)["direction"], tournee["direction"])


def test_le_retour_a_la_3d_par_son_bouton_et_par_un_changement_de_piece(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"), piece("perime", "autre"), depliees=True)
    page = ecran.page
    page.get_by_role("button", name="vue arrière").click()
    grand = page.locator(".grand")
    expect(grand.get_by_role("img", name="vue arrière")).to_be_visible()
    expect(page.locator(".legende-grand")).to_have_text("arrière")
    page.get_by_role("button", name="← 3D").click()
    expect(grand).to_be_hidden()
    page.get_by_role("button", name="vue iso arrière droite").click()
    expect(grand).to_be_visible()
    page.get_by_role("button", name="autre périmé").click()
    expect(grand).to_be_hidden()
    # Échap sans vue en grand est laissé aux autres usages : rien ne le consomme.
    consomme = page.evaluate(
        """() => {
      const e = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
      document.body.dispatchEvent(e);
      return e.defaultPrevented;
    }"""
    )
    assert consomme is False


def test_la_vue_en_grand_porte_la_marque_des_vues_png(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    page.get_by_role("button", name="vue face").click()
    image = page.locator(".image-grand")
    expect(image).to_be_visible()
    emettre(ecran, piece("en_cours", "ok"))
    expect(image).to_have_class(re.compile(r"\bgrise\b"))
    expect(page.locator("#zone-3d .bandeau")).to_have_text("en cours")
    emettre(ecran, piece("perime", "ok"))
    expect(image).not_to_have_class(re.compile(r"\bgrise\b"))
    expect(page.locator("#zone-3d .bandeau")).to_have_text("périmé")
    # Plus de PNG (état supprimé) : retour à la 3D.
    emettre(ecran, piece("jamais", "ok"))
    expect(image).to_be_hidden()


def test_la_3d_du_dernier_rendu_reussi_revient_apres_un_detour(ecran: Ecran) -> None:
    """generer vide out/<nom>/ à chaque run : au retour sur la pièce, son STL n'existe plus,
    la géométrie gardée est remontrée, avec l'angle gardé de l'état."""
    lus: list[str] = []
    ecran.page.on("request", lambda r: lus.append(r.url) if ".stl" in r.url else None)
    vues = {**AFFICHAGES["ok"]["vues"], "iso_avant_droite": AUTRE_ISO}
    autre = piece("ok", "autre", affichage={"stl": "autre/autre.stl"})
    ouvrir(ecran, piece("ok", "ok", affichage={"vues": vues}), autre)
    page = ecran.page
    charge(page, stl())
    # Un run : ni STL ni vues dans l'état, et le dossier de la pièce est vidé.
    emettre(ecran, piece("en_cours", "ok"), autre)
    ecran.sortie["exemple/exemple.stl"] = None
    page.get_by_role("button", name="autre OK").click()
    charge(page, stl("autre/autre.stl"))
    page.get_by_role("button", name="ok en cours").click()
    charge(page, stl())
    assert proche(camera(page)["direction"], unitaire(AUTRE_ISO[0])), camera(page)
    expect(page.locator(".texte-3d")).to_be_hidden()
    expect(page.locator("#zone-3d .bandeau")).to_have_text("en cours")
    # Le run échoue : la 3D reste celle du dernier rendu réussi, sous son bandeau.
    emettre(ecran, piece("echec", "ok", affichage={"vues": vues}), autre)
    expect(page.locator("#zone-3d .bandeau")).to_have_text(
        "dernier rendu réussi, pas la version actuelle"
    )
    expect(page.get_by_role("button", name="recadrer")).to_be_visible()
    assert lus.count(stl()) == 1, lus


def test_un_stl_illisible_le_dit_puis_s_efface_quand_il_se_relit(ecran: Ecran) -> None:
    ecran.sortie["exemple/exemple.stl"] = b"pas un STL"
    ouvrir(ecran, piece("ok", "ok"), piece("ok", "autre", affichage={"stl": "autre/autre.stl"}))
    page = ecran.page
    expect(page.locator(".texte-3d")).to_have_text("STL illisible : régénérer")
    expect(page.get_by_role("button", name="recadrer")).to_be_hidden()
    # Le même fichier, réécrit lisible, se relit au retour sur la pièce : le message s'efface.
    del ecran.sortie["exemple/exemple.stl"]
    page.get_by_role("button", name="autre OK").click()
    charge(page, stl("autre/autre.stl"))
    page.get_by_role("button", name="ok OK").click()
    charge(page, stl())
    expect(page.locator(".texte-3d")).to_be_hidden()
    expect(page.get_by_role("button", name="recadrer")).to_be_visible()


def test_un_chargement_depasse_est_ignore(ecran: Ecran) -> None:
    retenus: list[Route] = []
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    charge(page, stl())
    # Le STL du premier rendu tarde ; le second arrive d'abord.
    lent = "run-lent"
    seul_le_stl = re.compile(re.escape(f".stl?jeton={quote(lent, safe='')}") + "$")
    page.route(seul_le_stl, lambda route: retenus.append(route))
    emettre(ecran, piece("ok", "ok", affichage={"jeton": lent}))
    # Le gestionnaire de route tourne après l'envoi de la requête : l'attendre, borné à 5 s.
    for _ in range(500):
        if retenus:
            break
        page.wait_for_timeout(10)
    assert len(retenus) == 1
    rapide = "run-rapide"
    emettre(ecran, piece("ok", "ok", affichage={"jeton": rapide}))
    charge(page, stl(jeton=rapide))
    retenus[0].fulfill(status=200, body=pave(100, 100, 100))
    page.evaluate("new Promise((fin) => setTimeout(fin, 100))")
    expect(page.locator(ZONE)).to_have_attribute("data-chargee", stl(jeton=rapide))
    assert proche(camera(page)["cible"], [10, 5, 5]), camera(page)


def test_une_piece_agrandie_reste_entre_les_plans_de_coupe(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    charge(page, stl())
    tourner(page)
    direction = camera(page)["direction"]
    ecran.sortie["exemple/exemple.stl"] = pave(200, 200, 150)
    nouvelle = "nouveau-run"
    emettre(ecran, piece("ok", "ok", affichage={"jeton": nouvelle}))
    charge(page, stl(jeton=nouvelle))
    vu = camera(page)
    assert proche(vu["direction"], direction), vu
    # Toute la pièce, à au plus sa demi-diagonale de la cible, tient entre near et far.
    rayon = math.dist(vu["cible"], [0, 0, 0]) + math.dist([0, 0, 0], [200, 200, 150]) / 2
    assert vu["recul"] - rayon > 0.1, vu
    assert vu["recul"] + rayon < vu["loin"], vu


def test_la_vue_en_grand_suit_la_piece_choisie_quand_elle_disparait(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"), piece("perime", "autre"))
    page = ecran.page
    page.get_by_role("button", name="vue face").click()
    expect(page.locator(".grand")).to_be_visible()
    emettre(ecran, piece("perime", "autre"))
    expect(page.locator("#nom-piece")).to_have_text("autre")
    expect(page.locator(".grand")).to_be_hidden()


def test_le_focus_revient_a_plus_six_vues_quand_la_vignette_est_repliee(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"), depliees=True)
    page = ecran.page
    page.get_by_role("button", name="vue dessous").click()
    page.get_by_role("button", name="−6 vues").click()
    page.keyboard.press("Escape")
    expect(page.locator(".grand")).to_be_hidden()
    expect(page.get_by_role("button", name="+6 vues")).to_be_focused()


def test_le_focus_ne_se_perd_pas_quand_le_coeur_ferme_la_vue_en_grand(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    page.get_by_role("button", name="vue face").click()
    expect(page.get_by_role("button", name="← 3D")).to_be_focused()
    emettre(ecran, piece("jamais", "ok"))
    expect(page.locator(".grand")).to_be_hidden()
    # Plus aucune vignette ni « +6 vues » : le focus va à Générer, visible.
    expect(page.locator("#generer")).to_be_focused()


def test_le_grise_des_vues_png_passe_par_un_fondu(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    page.get_by_role("button", name="vue face").click()
    for selecteur in (".vignette img", ".image-grand", ".contenu-3d"):
        duree = page.locator(selecteur).first.evaluate("(e) => getComputedStyle(e).transition")
        assert "opacity 0.15s ease-out" in duree, (selecteur, duree)


def test_la_lumiere_suit_la_vue_et_pas_l_origine(ecran: Ecran) -> None:
    """Le même pavé, à l'origine puis à 100 mm de là, se cadre à l'identique : la lumière portée
    par la caméra l'éclaire de la même façon, faces comprises."""
    ecran.sortie["loin/loin.stl"] = pave(20, 10, 10, origine=(100, 100))
    ouvrir(ecran, piece("ok", "ok"), piece("ok", "loin", affichage={"stl": "loin/loin.stl"}))
    page = ecran.page
    charge(page, stl())

    def image() -> Image.Image:
        return Image.open(io.BytesIO(page.locator(".toile-3d").screenshot())).convert("L")

    pres = image()
    page.get_by_role("button", name="loin OK").click()
    charge(page, stl("loin/loin.stl"))
    assert proche(camera(page)["cible"], [110, 105, 5]), camera(page)
    loin = image()
    ecarts = [abs(a - b) for a, b in zip(pres.tobytes(), loin.tobytes(), strict=True)]
    assert sum(ecarts) / len(ecarts) < 2, sum(ecarts) / len(ecarts)


def test_une_piece_jamais_montree_ne_remontre_pas_un_rendu_efface(ecran: Ecran) -> None:
    """Une pièce jamais affichée n'a rien en mémoire : quand son run vide out/<nom>/, l'écran ne
    redemande ni son STL ni ses PNG effacés."""
    pngs = [chemin.replace("exemple/", "beta/") for chemin in AFFICHAGES["ok"]["pngs"]]
    ouvrir(ecran, piece("ok", "ok"), piece("ok", "beta", affichage={"stl": "beta/beta.stl", "pngs": pngs}))
    page = ecran.page
    charge(page, stl())
    for chemin in ["beta/beta.stl", *pngs]:
        ecran.sortie[chemin] = None
    emettre(ecran, piece("ok", "ok"), piece("en_cours", "beta"))
    page.get_by_role("button", name="beta en cours").click()
    expect(page.locator("#vues .vignette:not([hidden])")).to_have_count(0)
    expect(page.locator(".texte-3d")).to_be_hidden()
    emettre(ecran, piece("ok", "ok"), piece("echec", "beta", affichage={"pngs": []}))
    expect(page.locator(".texte-3d")).to_have_text("pas de STL : régénérer")


def test_les_vues_repliees_ne_se_chargent_qu_une_fois_depliees(ecran: Ecran) -> None:
    lus: list[str] = []
    ecran.page.on("request", lambda r: lus.append(r.url) if ".png" in r.url else None)
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    charges = "(sel) => [...document.querySelectorAll(sel)].every((i) => i.complete && i.naturalWidth)"
    page.wait_for_function(charges, arg=".vignette:not([data-secondaire]) img")
    assert not [url for url in lus if any(f"%2F{vue}.png" in url for vue in SECONDAIRES)], lus
    page.get_by_role("button", name="+6 vues").click()
    page.wait_for_function(charges, arg=".vignette[data-secondaire] img")
    assert all(any(f"%2F{vue}.png" in url for url in lus) for vue in SECONDAIRES), lus


def test_deux_runs_de_la_meme_seconde_se_relisent(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    charge(page, stl())
    # Même fin à la seconde, autre run : le jeton change, le STL se relit.
    ecran.sortie["exemple/exemple.stl"] = pave(30, 10, 10)
    emettre(ecran, piece("ok", "ok", affichage={"jeton": "second-run"}))
    charge(page, stl(jeton="second-run"))


def test_un_run_sans_png_efface_les_png_gardes_du_run_precedent(ecran: Ecran) -> None:
    ouvrir(ecran, piece("ok", "ok"))
    page = ecran.page
    charges = "(sel) => [...document.querySelectorAll(sel)].every((i) => i.complete && i.naturalWidth)"
    page.wait_for_function(charges, arg=".vignette:not([data-secondaire]) img")
    # Un run fini sans PNG, puis un nouveau run : rien du premier rendu ne revient.
    emettre(ecran, piece("echec_exception", "ok"))
    expect(page.locator(".vignette:visible")).to_have_count(0)
    emettre(ecran, piece("en_cours", "ok"))
    expect(page.locator("#ligne-etat")).to_have_attribute("data-etat", "en cours")
    expect(page.locator(".vignette:visible")).to_have_count(0)


def test_des_vues_repliees_puis_un_nouveau_rendu_ne_melangent_pas_deux_runs(ecran: Ecran) -> None:
    gardes = suivre_la_memoire(ecran.page)
    ouvrir(ecran, piece("ok", "ok"), depliees=True)
    page = ecran.page
    charges = "(sel) => [...document.querySelectorAll(sel)].every((i) => i.complete && i.naturalWidth)"
    page.wait_for_function(charges, arg=".vignette img")
    page.get_by_role("button", name="−6 vues").click()
    # Second rendu, vues repliées : seules les 4 principales se chargent sous son jeton.
    emettre(ecran, piece("ok", "ok", affichage={"jeton": "second"}))
    page.wait_for_function(
        "() => [...document.querySelectorAll('.vignette:not([data-secondaire]) img')]"
        ".every((i) => i.src.endsWith('jeton=second') && i.complete && i.naturalWidth)"
    )
    attendre_la_memoire(page, gardes, 4, fin="jeton=second")
    emettre(ecran, piece("en_cours", "ok"))
    page.get_by_role("button", name="+6 vues").click()
    # Les 4 vues du second rendu, gardées en mémoire ; aucune vue repliée du premier.
    expect(page.locator(".vignette:visible")).to_have_count(4)
    srcs = page.locator(".vignette:visible img").evaluate_all("(i) => i.map((e) => e.src)")
    assert all(src.startswith("blob:") for src in srcs), srcs


def test_les_png_charges_reviennent_apres_un_detour_meme_sans_cache(ecran: Ecran) -> None:
    page = ecran.page
    # Sans cache du navigateur : seule la mémoire de l'écran peut remontrer un PNG effacé.
    cdp = page.context.new_cdp_session(page)
    cdp.send("Network.enable")
    cdp.send("Network.setCacheDisabled", {"cacheDisabled": True})
    gardes = suivre_la_memoire(page)
    pngs = AFFICHAGES["ok"]["pngs"]
    autre = piece("ok", "autre", affichage={"pngs": [f.replace("exemple/", "autre/") for f in pngs]})
    ouvrir(ecran, piece("ok", "ok"), autre)
    attendre_la_memoire(page, gardes, 4)
    page.get_by_role("button", name="autre OK").click()
    for chemin in pngs:
        ecran.sortie[chemin] = None
    emettre(ecran, piece("en_cours", "ok"), autre)
    page.get_by_role("button", name="ok en cours").click()
    # Chromium remontre une adresse déjà décodée même sans cache ; WebKitGTK n'est pas vu : les
    # vignettes doivent venir de la mémoire de l'écran (`blob:`), pas des fichiers effacés.
    page.wait_for_function(
        "() => [...document.querySelectorAll('.vignette:not([data-secondaire]) img')]"
        ".every((i) => !i.closest('figure').hidden && i.src.startsWith('blob:')"
        " && i.complete && i.naturalWidth > 0)"
    )


def _pieces_lot_3d(page: Page) -> list[dict[str, Any]]:
    return page.evaluate("import('./vue3d.js').then((m) => m.piecesLot())")


def _lot_deux_stl(
    stl_a: str | None = "lot_test/a/a.stl",
    stl_b: str | None = "lot_test/b/b.stl",
    cas_a: str = "ok",
    cas_b: str = "ok",
) -> dict[str, Any]:
    pa = piece(cas_a, "lot_test/a", affichage={"stl": stl_a})
    pb = piece(cas_b, "lot_test/b", affichage={"stl": stl_b})
    return banc.lot("lot_test", [pa, pb])


def test_vue_3d_lot_plateau_origine_sans_mutation_et_persistance(ecran: Ecran) -> None:
    # Deux pavés qui se chevauchent aux coordonnées d'origine, élevés ou décalés.
    ecran.sortie["lot_test/a/a.stl"] = pave(20, 10, 10, origine=(0.0, 0.0))
    ecran.sortie["lot_test/b/b.stl"] = pave(15, 10, 10, origine=(5.0, 0.0))
    lus: list[str] = []
    ecran.page.on("request", lambda r: lus.append(r.url) if ".stl" in r.url else None)
    ouvrir(ecran, _lot_deux_stl())
    page = ecran.page
    expect(page.locator(ZONE)).to_have_attribute("data-mode-lot", "plateau")
    expect(page.locator("#mode-plateau")).to_have_attribute("aria-pressed", "true")
    expect(page.locator("#mode-origine")).to_have_attribute("aria-pressed", "false")

    # Mode Plateau : zéro chevauchement, espacement 10 mm, min.z = 0, géométrie non mutée.
    en_plateau = _pieces_lot_3d(page)
    assert len(en_plateau) == 2
    a, b = en_plateau
    assert abs(a["boite"]["min"][2]) < 1e-6 and abs(b["boite"]["min"][2]) < 1e-6
    ecart_x = b["boite"]["min"][0] - a["boite"]["max"][0]
    assert ecart_x == pytest.approx(10.0, abs=1e-4)
    assert a["geometrieMin"] == pytest.approx([0.0, 0.0, 0.0], abs=1e-4)
    assert b["geometrieMin"] == pytest.approx([5.0, 0.0, 0.0], abs=1e-4)
    assert len(lus) == 2

    # Bascule vers Origine : coordonnées brutes, aucune relecture STL, préférence enregistrée.
    page.locator("#mode-origine").click()
    expect(page.locator(ZONE)).to_have_attribute("data-mode-lot", "origine")
    expect(page.locator("#mode-origine")).to_have_attribute("aria-pressed", "true")
    assert ecran.appels("noter_preferences")[-1]["preferences"]["mode_lot_3d"] == "origine"
    en_origine = _pieces_lot_3d(page)
    assert en_origine[0]["position"] == [0, 0, 0]
    assert en_origine[1]["position"] == [0, 0, 0]
    assert en_origine[1]["boite"]["min"] == pytest.approx([5.0, 0.0, 0.0], abs=1e-4)
    assert len(lus) == 2

    # Retour en Plateau : toujours aucune relecture STL.
    page.locator("#mode-plateau").click()
    expect(page.locator(ZONE)).to_have_attribute("data-mode-lot", "plateau")
    assert len(lus) == 2


def test_vue_3d_lot_plateau_multi_rangees_et_decalage_z(ecran: Ecran) -> None:
    # 5 pièces : colonnes = ceil(sqrt(5)) = 3 -> 3 sur rangée 1 (dy max 30), 2 sur rangée 2 (dy max 24).
    specs = [
        ("p1", 10.0, 10.0, 8.0, (0.0, 0.0, 0.0)),
        ("p2", 20.0, 30.0, 12.0, (0.0, 0.0, 0.0)),
        ("p3", 14.0, 20.0, 6.0, (0.0, 0.0, 0.0)),
        ("p4", 16.0, 12.0, 10.0, (2.0, -4.0, 3.5)),
        ("p5", 24.0, 24.0, 14.0, (0.0, 0.0, 0.0)),
    ]
    sous = []
    for nom, dx, dy, dz, orig in specs:
        chemin = f"lot5/{nom}/{nom}.stl"
        ecran.sortie[chemin] = pave(dx, dy, dz, origine=orig)
        sous.append(piece("ok", f"lot5/{nom}", affichage={"stl": chemin}))
    ouvrir(ecran, banc.lot("lot5", sous))
    page = ecran.page
    expect(page.locator(ZONE)).to_have_attribute("data-mode-lot", "plateau")

    places = _pieces_lot_3d(page)
    assert len(places) == 5
    r1, r2 = places[:3], places[3:]

    # Toutes posées sur Z = 0, géométrie de p4 intacte malgré son décalage Z = 3.5.
    for item in places:
        assert item["boite"]["min"][2] == pytest.approx(0.0, abs=1e-4)
    assert r2[0]["geometrieMin"] == pytest.approx([2.0, -4.0, 3.5], abs=1e-4)

    # Rangée 1 : espacement X de 10 mm, centrée horizontalement, centrée verticalement dans dy = 30.
    assert r1[1]["boite"]["min"][0] - r1[0]["boite"]["max"][0] == pytest.approx(10.0, abs=1e-4)
    assert r1[2]["boite"]["min"][0] - r1[1]["boite"]["max"][0] == pytest.approx(10.0, abs=1e-4)
    assert (r1[0]["boite"]["min"][0] + r1[2]["boite"]["max"][0]) / 2 == pytest.approx(0.0, abs=1e-4)
    centre_y_r1 = (r1[1]["boite"]["min"][1] + r1[1]["boite"]["max"][1]) / 2
    for item in r1:
        assert (item["boite"]["min"][1] + item["boite"]["max"][1]) / 2 == pytest.approx(
            centre_y_r1, abs=1e-4
        )

    # Rangée 2 partielle : centrée horizontalement, décalée de 10 mm après rangée 1, centrée dans dy = 24.
    assert r2[1]["boite"]["min"][0] - r2[0]["boite"]["max"][0] == pytest.approx(10.0, abs=1e-4)
    assert (r2[0]["boite"]["min"][0] + r2[1]["boite"]["max"][0]) / 2 == pytest.approx(0.0, abs=1e-4)
    ecart_y = min(p["boite"]["min"][1] for p in r2) - max(p["boite"]["max"][1] for p in r1)
    assert ecart_y == pytest.approx(10.0, abs=1e-4)
    centre_y_r2 = (r2[1]["boite"]["min"][1] + r2[1]["boite"]["max"][1]) / 2
    for item in r2:
        assert (item["boite"]["min"][1] + item["boite"]["max"][1]) / 2 == pytest.approx(
            centre_y_r2, abs=1e-4
        )


def test_vue_3d_lot_ignore_reponse_tardive_apres_changement_de_selection(ecran: Ecran) -> None:
    retenues: list[Route] = []
    stl_ok = pave(20, 10, 10)
    ecran.sortie["lot_a/a/a.stl"] = stl_ok
    ecran.sortie["lot_a/b/b.stl"] = stl_ok
    ecran.sortie["solo/solo.stl"] = pave(30, 15, 12)
    ecran.sortie["lot_b/x/x.stl"] = pave(12, 12, 12)
    ecran.sortie["lot_b/y/y.stl"] = pave(18, 12, 12)
    motif_b = re.compile(r"lot_a(?:%2F|/)b(?:%2F|/)b\.stl")
    ecran.page.route(motif_b, lambda route: retenues.append(route))

    lot_a = banc.lot(
        "lot_a",
        [
            piece("ok", "lot_a/a", affichage={"stl": "lot_a/a/a.stl"}),
            piece("ok", "lot_a/b", affichage={"stl": "lot_a/b/b.stl"}),
        ],
    )
    solo = piece("ok", "solo", affichage={"stl": "solo/solo.stl"})
    lot_b = banc.lot(
        "lot_b",
        [
            piece("ok", "lot_b/x", affichage={"stl": "lot_b/x/x.stl"}),
            piece("ok", "lot_b/y", affichage={"stl": "lot_b/y/y.stl"}),
        ],
    )
    page = ecran.page
    with page.expect_request(motif_b):
        ouvrir(ecran, lot_a, solo, lot_b)
    expect(page.locator("#zone-3d .bandeau")).to_have_text("chargement…")
    assert retenues

    # Bascule vers une pièce seule avant résolution du lot_a : la réponse tardive est ignorée.
    page.locator('.ligne-piece[data-nom="solo"]').click()
    charge(page, stl("solo/solo.stl"))
    expect(page.locator("#zone-3d .bandeau")).to_be_hidden()
    with page.expect_response(motif_b):
        retenues.pop(0).fulfill(
            status=200,
            body=stl_ok,
            content_type="model/stl",
            headers={"Access-Control-Allow-Origin": "*"},
        )
    page.evaluate(
        "() => new Promise((r) => setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(r)), 50))"
    )
    charge(page, stl("solo/solo.stl"))
    assert _pieces_lot_3d(page) == []
    expect(page.locator("#zone-3d .bandeau")).to_be_hidden()

    # Même garde en basculant d'un lot retenu vers un autre lot, avec réponse tardive illisible.
    with page.expect_request(motif_b):
        page.locator('.ligne-piece[data-nom="lot_a"]').click()
    assert retenues
    page.locator('.ligne-piece[data-nom="lot_b"]').click()
    expect(page.locator(ZONE)).to_have_attribute("data-chargee", re.compile(r"lot_b"))
    expect(page.locator("#zone-3d .bandeau")).to_be_hidden()
    with page.expect_response(motif_b):
        retenues.pop(0).fulfill(
            status=200,
            body=bytes(84),
            content_type="model/stl",
            headers={"Access-Control-Allow-Origin": "*"},
        )
    page.evaluate(
        "() => new Promise((r) => setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(r)), 50))"
    )
    expect(page.locator(ZONE)).to_have_attribute("data-chargee", re.compile(r"lot_b"))
    assert len(_pieces_lot_3d(page)) == 2
    expect(page.locator("#zone-3d .bandeau")).to_be_hidden()


def test_vue_3d_lot_clic_300ms_vs_dblclick_et_survol(ecran: Ecran) -> None:
    ecran.sortie["lot_test/a/a.stl"] = pave(20, 20, 15, origine=(0.0, 0.0))
    ecran.sortie["lot_test/b/b.stl"] = pave(20, 20, 15, origine=(0.0, 0.0))
    ouvrir(ecran, _lot_deux_stl(), mode_lot_3d="plateau")
    page = ecran.page
    expect(page.locator(ZONE)).to_have_attribute("data-mode-lot", "plateau")
    depart = camera(page)
    pieces = _pieces_lot_3d(page)
    assert len(pieces) == 2 and pieces[1]["ecran"]
    bx, by = pieces[1]["ecran"]

    # Survol précis sur la pièce b : légende « b » et arêtes en --texte (#e6e3dc, D3).
    page.mouse.move(bx, by)
    expect(page.locator("#legende-survol")).to_have_text("b")
    etat_survol = _pieces_lot_3d(page)
    assert etat_survol[1]["survolee"] is True
    assert etat_survol[1]["aretesCouleur"] == "#e6e3dc"
    assert etat_survol[0]["aretesCouleur"] == "#15171a"

    # Sortie de la toile : arêtes remises en --fond et légende cachée.
    page.mouse.move(5, 5)
    expect(page.locator("#legende-survol")).to_be_hidden()
    assert _pieces_lot_3d(page)[1]["aretesCouleur"] == "#15171a"

    # Double-clic (même espacé) : recadre la caméra et annule le minuteur 300 ms.
    tourner(page)
    assert not proche(camera(page)["direction"], depart["direction"], 1e-3)
    page.mouse.dblclick(bx, by, delay=80)
    assert proche(camera(page)["direction"], depart["direction"]), camera(page)
    page.wait_for_timeout(500)
    expect(page.locator("#nom-piece")).to_have_text("lot_test")

    # Glisser (> 4 px) : ne déclenche pas d'ouverture de sous-pièce.
    tourner(page, dx=30, dy=10)
    page.wait_for_timeout(500)
    expect(page.locator("#nom-piece")).to_have_text("lot_test")
    page.get_by_role("button", name="recadrer").click()

    # Clic simple sur la pièce b : ouvre précisément « lot_test / b » après 300 ms.
    bx, by = _pieces_lot_3d(page)[1]["ecran"]
    page.mouse.click(bx, by)
    expect(page.locator("#nom-piece")).to_have_text("lot_test / b")
    expect(page.locator("#sous-lot_test")).to_be_visible()


def test_vue_3d_lot_cache_gardes_iso_et_etats_en_cours_echec(ecran: Ecran) -> None:
    ecran.sortie["lot_test/a/a.stl"] = pave(20, 10, 10)
    ecran.sortie["lot_test/b/b.stl"] = pave(15, 10, 10)
    lus: list[str] = []
    ecran.page.on("request", lambda r: lus.append(r.url) if ".stl" in r.url else None)
    vues_iso = {**AFFICHAGES["ok"]["vues"], "iso_avant_droite": AUTRE_ISO}
    pa = piece("ok", "lot_test/a", affichage={"stl": "lot_test/a/a.stl", "vues": vues_iso})
    pb = piece("ok", "lot_test/b", affichage={"stl": "lot_test/b/b.stl", "vues": vues_iso})
    lot_initial = banc.lot("lot_test", [pa, pb])
    ouvrir(ecran, lot_initial, lots_deplies=["lot_test"])
    page = ecran.page
    expect(page.locator(ZONE)).to_have_attribute("data-mode-lot", "plateau")

    # Caméra de départ calée sur vues.iso_avant_droite fourni par le cœur.
    assert proche(camera(page)["direction"], unitaire(AUTRE_ISO[0])), camera(page)
    assert len(lus) == 2

    # Régénération partielle de b seule : seule b.stl est relue (3 requêtes au total).
    pb_v2 = piece("ok", "lot_test/b", affichage={"stl": "lot_test/b/b.stl", "jeton": "v2", "vues": vues_iso})
    emettre(ecran, banc.lot("lot_test", [pa, pb_v2]))
    expect(page.locator(ZONE)).to_have_attribute("data-chargee", re.compile(r"jeton=v2"))
    assert len(lus) == 3

    # Navigation lot -> sous-pièce -> lot : cache vue.gardes réutilisé sans aucune relecture.
    page.locator('.ligne-piece[data-nom="lot_test/a"]').click()
    charge(page, stl("lot_test/a/a.stl"))
    page.locator('.ligne-piece[data-nom="lot_test"]').click()
    expect(page.locator(ZONE)).to_have_attribute("data-mode-lot", "plateau")
    assert len(lus) == 3

    # Lot en cours puis ÉCHEC (stl=None) : les STL mémorisés restent affichés sous leurs bandeaux.
    lot_en_cours = banc.lot(
        "lot_test",
        [
            piece("en_cours", "lot_test/a"),
            piece("ok", "lot_test/b", affichage={"stl": "lot_test/b/b.stl", "jeton": "v2", "vues": vues_iso}),
        ],
    )
    emettre(ecran, lot_en_cours)
    expect(page.locator(".contenu-3d")).to_have_class(re.compile(r"\bgrise\b"))
    expect(page.locator("#zone-3d .bandeau")).to_have_text("en cours")
    assert len(_pieces_lot_3d(page)) == 2

    lot_echec = banc.lot(
        "lot_test",
        [
            piece("echec", "lot_test/a"),
            piece("ok", "lot_test/b", affichage={"stl": "lot_test/b/b.stl", "jeton": "v2", "vues": vues_iso}),
        ],
    )
    emettre(ecran, lot_echec)
    expect(page.locator("#zone-3d .bandeau")).to_have_text(
        "dernier rendu réussi, pas la version actuelle"
    )
    assert len(_pieces_lot_3d(page)) == 2


def test_vue_3d_lot_chargement_partiel_illisible_zero_stl_et_stl_vide(ecran: Ecran) -> None:
    # 1) Chargement initial différé : bandeau « chargement… », puis rejet STL 0 triangle via CORS valide.
    retenues: list[Route] = []
    ecran.sortie["lot_test/a/a.stl"] = pave(20, 10, 10)
    ecran.sortie["lot_test/b/b.stl"] = pave(20, 10, 10)
    ecran.page.route(re.compile(r"b\.stl"), lambda route: retenues.append(route))
    ouvrir(ecran, _lot_deux_stl(), piece("ok", "solo_vide", affichage={"stl": "solo_vide/solo.stl"}))
    page = ecran.page
    expect(page.locator("#zone-3d .bandeau")).to_have_text("chargement…")
    for _ in range(200):
        if retenues:
            break
        page.wait_for_timeout(10)
    assert retenues
    # STL binaire à 0 triangle (84 octets) servi avec CORS valide : rejeté par preparer().
    stl_vide = bytes(84)
    retenues[0].fulfill(
        status=200,
        body=stl_vide,
        content_type="model/stl",
        headers={"Access-Control-Allow-Origin": "*"},
    )
    expect(page.locator("#zone-3d .bandeau")).to_have_text("1/2 pièces affichées · 1 STL illisible(s)")
    assert len(_pieces_lot_3d(page)) == 1

    # 2) Lot dont 100 % des STL sont illisibles (ou coordonnées aberrantes) : message régénérer.
    ecran.sortie["lot_test/a/a.stl"] = pave(20, 10, 10, origine=(1e7, 0.0))
    lot_tout_casse = banc.lot(
        "lot_test",
        [
            piece("ok", "lot_test/a", affichage={"stl": "lot_test/a/a.stl", "jeton": "casse"}),
            piece("ok", "lot_test/b", affichage={"stl": "lot_test/b/b.stl", "jeton": "casse"}),
        ],
    )
    ecran.page.unroute(re.compile(r"b\.stl"))
    ecran.sortie["lot_test/b/b.stl"] = stl_vide
    emettre(ecran, lot_tout_casse, piece("ok", "solo_vide", affichage={"stl": "solo_vide/solo.stl"}))
    expect(page.locator(".texte-3d")).to_have_text("STL illisible : régénérer")
    expect(page.locator("#mode-lot-3d")).to_be_hidden()

    # 3) STL 0 triangle sur pièce seule : rejeté aussi par preparer().
    ecran.sortie["solo_vide/solo.stl"] = stl_vide
    page.locator('.ligne-piece[data-nom="solo_vide"]').click()
    expect(page.locator(".texte-3d")).to_have_text("STL illisible : régénérer")

    # 4) Lot partiel (1/2 pièces avec STL) : bandeau « 1/2 pièces affichées ».
    ecran.sortie["lot_test/a/a.stl"] = pave(20, 10, 10)
    partiel = _lot_deux_stl(stl_a="lot_test/a/a.stl", stl_b=None, cas_a="ok", cas_b="jamais")
    emettre(ecran, partiel)
    expect(page.locator("#zone-3d .bandeau")).to_have_text("1/2 pièces affichées")
    expect(page.locator("#mode-lot-3d")).to_be_visible()

    # 5) Lot avec 0 STL : message explicite et bouton Générer le lot.
    vide = _lot_deux_stl(stl_a=None, stl_b=None, cas_a="jamais", cas_b="jamais")
    emettre(ecran, vide)
    expect(page.locator(".texte-3d")).to_have_text("Aucun STL généré pour ce lot")
    expect(page.locator(".generer-3d")).to_be_visible()
    expect(page.locator(".generer-3d")).to_have_text("Générer le lot")
    expect(page.locator("#mode-lot-3d")).to_be_hidden()
    expect(page.locator("#recadrer")).to_be_hidden()


def test_vue_3d_lot_sans_webgl2_affiche_repli_explicite(ecran: Ecran) -> None:
    ecran.page.add_init_script("HTMLCanvasElement.prototype.getContext = () => null;")
    lot_vide = _lot_deux_stl(stl_a=None, stl_b=None, cas_a="jamais", cas_b="jamais")
    ouvrir(ecran, lot_vide)
    page = ecran.page
    expect(page.locator(".texte-3d")).to_have_text(
        "Vue 3D combinée indisponible sans WebGL 2 — ouvrir une pièce du lot pour ses vues PNG"
    )
    expect(page.locator(".generer-3d")).to_be_visible()
    expect(page.locator("#mode-lot-3d")).to_be_hidden()
    expect(page.locator("#recadrer")).to_be_hidden()

    # Lot déjà généré sans WebGL 2 : masque .generer-3d et ouvrir une sous-pièce montre ses PNG.
    emettre(ecran, _lot_deux_stl())
    expect(page.locator(".generer-3d")).to_be_hidden()
    page.locator('.ligne-piece-lot[data-nom="lot_test/a"]').click()
    expect(page.locator(".repli-iso")).to_be_visible()


def _chevauche(a: dict[str, float], b: dict[str, float]) -> bool:
    return not (
        a["x"] + a["width"] <= b["x"]
        or b["x"] + b["width"] <= a["x"]
        or a["y"] + a["height"] <= b["y"]
        or b["y"] + b["height"] <= a["y"]
    )


def test_barre_3d_sans_collision_a_1100_par_480_y_compris_en_grand(ecran: Ecran) -> None:
    ecran.page.set_viewport_size({"width": 1100, "height": 480})
    ecran.sortie["lot_test/a/a.stl"] = pave(20, 10, 10)
    ecran.sortie["lot_test/b/b.stl"] = bytes(84)
    # Bandeau le plus long : dernier rendu réussi + partiel + illisible.
    long_bandeau = banc.lot(
        "lot_test",
        [
            piece("ok", "lot_test/a", affichage={"stl": "lot_test/a/a.stl"}),
            piece("ok", "lot_test/b", affichage={"stl": "lot_test/b/b.stl"}),
        ],
        affichage={
            "vue_3d": "dernier réussi",
            "bandeau_3d": {
                "texte": "dernier rendu réussi, pas la version actuelle",
                "meme_vide": False,
            },
        },
    )
    ouvrir(ecran, long_bandeau)
    page = ecran.page
    expect(page.locator("#zone-3d .bandeau")).to_have_text(
        "dernier rendu réussi, pas la version actuelle · 1/2 pièces affichées · 1 STL illisible(s)"
    )
    expect(page.locator("#mode-lot-3d")).to_be_visible()
    expect(page.locator("#recadrer")).to_be_visible()

    b_zone = page.locator("#zone-3d").bounding_box()
    b_bandeau = page.locator("#zone-3d .bandeau").bounding_box()
    b_segment = page.locator("#mode-lot-3d").bounding_box()
    b_recadrer = page.locator("#recadrer").bounding_box()
    assert b_zone and b_bandeau and b_segment and b_recadrer
    assert not _chevauche(b_bandeau, b_segment), (b_bandeau, b_segment)
    assert not _chevauche(b_segment, b_recadrer), (b_segment, b_recadrer)
    assert not _chevauche(b_bandeau, b_recadrer), (b_bandeau, b_recadrer)
    assert b_recadrer["x"] + b_recadrer["width"] <= b_zone["x"] + b_zone["width"] + 1

    # En vue .grand sur une sous-pièce périmée : Plateau|Origine et recadrer masqués,
    # et le bandeau ne recouvre jamais le bouton « ← 3D ».
    emettre(ecran, _lot_deux_stl(stl_a="lot_test/a/a.stl", stl_b=None, cas_a="perime", cas_b="jamais"))
    page.locator('.ligne-piece-lot[data-nom="lot_test/a"]').click()
    page.get_by_role("button", name="vue dessus").click()
    expect(page.locator(".grand")).to_be_visible()
    expect(page.locator("#mode-lot-3d")).to_be_hidden()
    expect(page.locator("#recadrer")).to_be_hidden()
    expect(page.locator("#zone-3d .bandeau")).to_be_visible()
    b_retour = page.locator("#retour-3d").bounding_box()
    b_bandeau_grand = page.locator("#zone-3d .bandeau").bounding_box()
    assert b_retour and b_bandeau_grand
    assert not _chevauche(b_retour, b_bandeau_grand), (b_retour, b_bandeau_grand)


def test_ebauche_avec_schema_affiche_automatiquement_et_bascule_zoom(ecran: Ecran) -> None:
    ecran.schemas["boite/schemas/schema_cotes.png"] = png(1600, 1000)
    ecran.schemas["boite/schemas/schema_coupe.png"] = png(800, 600)
    ouvrir(
        ecran,
        ebauche(
            "boite",
            schemas=[
                schema("boite", "schema_cotes.png", "v1"),
                schema("boite", "schema_coupe.png", "v1"),
            ],
        ),
    )
    page = ecran.page
    cadre = page.locator(".cadre-grand")
    image = page.locator(".image-grand")
    expect(page.locator(".grand")).to_be_visible()
    expect(page.locator("#retour-3d")).to_be_hidden()
    expect(page.locator(".message-3d")).to_be_hidden()
    expect(page.locator(".legende-grand")).to_have_text("schema_cotes")
    expect(cadre).to_have_class(re.compile(r"\bajuste\b"))
    zoom = page.locator("#zoom-grand")
    expect(zoom).to_be_visible()
    expect(zoom).to_have_text("100 %")
    expect(image).to_be_visible()
    boite_ajustee = image.bounding_box()
    assert boite_ajustee and boite_ajustee["width"] < 1600

    # Bascule 100 % -> taille native, puis retour à Ajuster.
    zoom.click()
    expect(cadre).not_to_have_class(re.compile(r"\bajuste\b"))
    expect(zoom).to_have_text("Ajuster")
    boite_reelle = image.bounding_box()
    assert boite_reelle and round(boite_reelle["width"]) == 1600
    zoom.click()
    expect(cadre).to_have_class(re.compile(r"\bajuste\b"))
    expect(zoom).to_have_text("100 %")

    # Section Schémas à droite : clic sur le second schéma change l'affichage.
    expect(page.locator("#titre-schemas")).to_have_text("Schémas (2)")
    page.locator('#grille-schemas .vignette[data-schema="schema_coupe.png"] .ouvrir').click()
    expect(page.locator(".legende-grand")).to_have_text("schema_coupe")
    # Échap sur ébauche ne ferme pas le schéma (pas de 3D derrière).
    page.keyboard.press("Escape")
    expect(page.locator(".grand")).to_be_visible()


def test_piece_et_lot_ouvrent_un_schema_puis_reviennent_a_la_3d_et_rechargent_au_jeton(
    ecran: Ecran,
) -> None:
    s1 = schema("ok", "plan.png", "v1")
    ouvrir(ecran, piece("ok", "ok", schemas=[s1]), ebauche("sans_schema"))
    page = ecran.page
    expect(page.locator("#schemas")).to_be_visible()
    expect(page.locator("#titre-schemas")).to_have_text("Schémas")
    expect(page.locator(".grand")).to_be_hidden()

    bouton = page.locator('#grille-schemas .vignette[data-schema="plan.png"] .ouvrir')
    bouton.click()
    expect(page.locator(".grand")).to_be_visible()
    expect(page.locator("#retour-3d")).to_be_visible()
    expect(page.locator("#retour-3d")).to_be_focused()
    expect(page.locator("#zone-3d .bandeau")).to_be_hidden()
    src_v1 = page.locator(".image-grand").get_attribute("src")
    assert src_v1 and "jeton=v1" in src_v1

    # Mise à jour du jeton par le cœur : l'image se recharge.
    emettre(
        ecran,
        piece("ok", "ok", schemas=[schema("ok", "plan.png", "v2")]),
        ebauche("sans_schema"),
    )
    src_v2 = page.locator(".image-grand").get_attribute("src")
    assert src_v2 and "jeton=v2" in src_v2

    # Échap revient à la 3D et rend le focus à la vignette du schéma.
    page.keyboard.press("Escape")
    expect(page.locator(".grand")).to_be_hidden()
    expect(bouton).to_be_focused()

    # Suppression du schéma pendant qu'il est ouvert : fermeture propre sans erreur.
    bouton.click()
    expect(page.locator(".grand")).to_be_visible()
    emettre(ecran, piece("ok", "ok", schemas=[]), ebauche("sans_schema"))
    expect(page.locator(".grand")).to_be_hidden()
    expect(page.locator("#schemas")).to_be_hidden()

    # Ébauche sans schéma : message « En conception » inchangé.
    page.get_by_role("button", name="sans_schema jamais généré").click()
    expect(page.locator(".message-3d")).to_be_visible()
    expect(page.locator("#schemas")).to_be_hidden()


def test_schema_illisible_affiche_un_message_puis_se_retablit(ecran: Ecran) -> None:
    ecran.schemas["boite/schemas/casse.png"] = b"pas un png"
    ouvrir(ecran, ebauche("boite", schemas=[schema("boite", "casse.png", "v1")]))
    page = ecran.page
    expect(page.locator("#erreur-grand")).to_be_visible()
    expect(page.locator("#erreur-grand")).to_have_text("Schéma illisible : casse.png")
    expect(page.locator(".image-grand")).to_be_hidden()

    # Remplacé par un PNG valide avec nouveau jeton : l'image réapparaît.
    ecran.schemas["boite/schemas/casse.png"] = png(200, 100)
    emettre(ecran, ebauche("boite", schemas=[schema("boite", "casse.png", "v2")]))
    expect(page.locator("#erreur-grand")).to_be_hidden()
    expect(page.locator(".image-grand")).to_be_visible()
