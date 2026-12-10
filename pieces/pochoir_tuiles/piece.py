"""Pochoir à tuiles : demi-plaque mince percée de 9 trous ronds en quinconce.

Le pochoir complet (256 × 375 mm, 18 tuiles) dépasse le plateau : il se fait en deux moitiés
identiques. On imprime cette pièce deux fois et on retourne la seconde (demi-tour autour de
l'axe X) : sa lèvre, du côté du raccord, vient se poser sur celle de la première, à
mi-épaisseur, et le dessus reste affleurant. Rien n'est collé : les moitiés se séparent pour
le lavage.

Posé sur une toile de cuisson, on étale l'appareil à la spatule dans les trous, on arase sur
le dessus, puis on soulève le pochoir avant d'enfourner : l'épaisseur de la plaque fait celle
des tuiles. Le pochoir ne va jamais au four.

Repère de la pièce imprimée : le raccord est le long de Y = 0, la moitié s'étend vers -Y ;
sa lèvre (moitié basse de l'épaisseur) dépasse vers +Y. S'imprime à plat, aucun surplomb.
Trous droits, sans chanfrein : un chanfrein dessous laisserait fuser la pâte, un chanfrein
dessus épaissirait le bord des tuiles.
"""

from math import hypot

from build123d import Axis, Box, Cylinder, Part, Pos, fillet

MATERIAU = "PLA"

LARGEUR = 250.0  # selon X ; 3 mm de marge de chaque côté du plateau (256)
LONGUEUR_TOTALE = 375.0  # pochoir assemblé, selon Y (choix de l'utilisateur)
EPAISSEUR = 2.0  # = épaisseur des tuiles (choix de l'utilisateur)
DIAMETRE_TROU = 60.0  # = diamètre des tuiles, cote nominale sans jeu (aucun ajustement)
BORD = 8.0  # matière entre le bord extérieur (côté opposé au raccord) et les trous
RANGEES = 3  # rangées de trous par moitié ; une sur deux décalée d'un demi-pas selon X
TROUS_PAR_RANGEE = 3
ECART_MINI = 7.0  # matière minimale entre deux trous voisins (tuiles qui s'étalent)
RECOUVREMENT = 6.0  # largeur où les deux lèvres se superposent, centrée sur le raccord
JEU_RACCORD = 0.2  # entre le bout d'une lèvre et l'épaulement de l'autre moitié
MATIERE_RACCORD = 3.0  # pleine épaisseur entre l'épaulement et les trous de la rangée voisine
RAYON_COIN = 6.0  # coins extérieurs de la plaque, pour la main

_LONGUEUR = LONGUEUR_TOTALE / 2  # d'une moitié, du bord extérieur au raccord
_LEVRE = EPAISSEUR / 2
# Distance du raccord (Y = 0) au bord des trous de la rangée la plus proche.
_DEGAGEMENT_RACCORD = RECOUVREMENT / 2 + MATIERE_RACCORD

PAS_X = 72.0  # entraxe dans une rangée ; motif centré, les bords latéraux prennent le reste
PAS_Y = (_LONGUEUR - BORD - DIAMETRE_TROU - _DEGAGEMENT_RACCORD) / (RANGEES - 1)


def centres_trous() -> list[tuple[float, float]]:
    """Rangée 0 contre le raccord, non décalée : après retournement, elle fait face à la
    même rangée de l'autre moitié, alignée trou pour trou."""
    x0 = -(TROUS_PAR_RANGEE - 1 + 0.5) * PAS_X / 2
    y0 = -(_DEGAGEMENT_RACCORD + DIAMETRE_TROU / 2)
    centres = []
    for rangee in range(RANGEES):
        decalage = 0.5 * PAS_X if rangee % 2 else 0.0
        for i in range(TROUS_PAR_RANGEE):
            centres.append((x0 + decalage + i * PAS_X, y0 - rangee * PAS_Y))
    return centres


def ecarts() -> dict[str, float]:
    """Matière entre deux trous voisins, pochoir assemblé."""
    return {
        "rangée": PAS_X - DIAMETRE_TROU,
        "diagonale": hypot(PAS_X / 2, PAS_Y) - DIAMETRE_TROU,
        "raccord": 2 * _DEGAGEMENT_RACCORD,
    }


def construire() -> Part:
    if min(ecarts().values()) < ECART_MINI:
        raise ValueError(f"trous trop serrés : {ecarts()} < {ECART_MINI} mm")

    # Pleine épaisseur du bord extérieur jusqu'à l'épaulement, en Y = -RECOUVREMENT / 2.
    long_plein = _LONGUEUR - RECOUVREMENT / 2
    plaque = Pos(0, -_LONGUEUR + long_plein / 2, EPAISSEUR / 2) * Box(
        LARGEUR, long_plein, EPAISSEUR
    )
    coins = plaque.edges().filter_by(Axis.Z).group_by(Axis.Y)[0]
    plaque = fillet(coins, RAYON_COIN)

    # Lèvre basse, de l'épaulement jusqu'à JEU_RACCORD de l'épaulement de l'autre moitié.
    long_levre = RECOUVREMENT - JEU_RACCORD
    plaque += Pos(0, -RECOUVREMENT / 2 + long_levre / 2, _LEVRE / 2) * Box(
        LARGEUR, long_levre, _LEVRE
    )

    for x, y in centres_trous():
        plaque -= Pos(x, y, EPAISSEUR / 2) * Cylinder(DIAMETRE_TROU / 2, EPAISSEUR * 2)
    return plaque
