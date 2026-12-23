"""Pion noir posé dans la cloche de `cadeau_didier` : il porte le boulon `cadeau_didier/boulon`.

Il entre dans la cloche avec son jeu, se colle sur le socle (la cloche sert de gabarit de
centrage), et le boulon se colle dans son trou borgne.
"""

from build123d import Align, Axis, Cylinder, Part, Pos, chamfer

from commun.jeux import jeu
from pieces.cadeau_didier.socle.piece import CLOCHE_D_INT, JEU_CLOCHE, MATERIAU
from pieces.cadeau_didier.boulon.piece import DIAMETRE

HAUTEUR = 10.0
ENFONCEMENT = 8.0  # du boulon
CHANFREIN_DESSUS = 1.0
CHANFREIN_PLATEAU = 0.4
JEU_PION = 0.6  # au diamètre, en plus du jeu cloche : le verre est ovale

BAS = (Align.CENTER, Align.CENTER, Align.MIN)


def construire() -> Part:
    pion = Cylinder((CLOCHE_D_INT - JEU_CLOCHE - JEU_PION) / 2, HAUTEUR, align=BAS)
    pion = chamfer(pion.edges().group_by(Axis.Z)[-1], CHANFREIN_DESSUS)
    pion = chamfer(pion.edges().group_by(Axis.Z)[0], CHANFREIN_PLATEAU)
    trou = Cylinder((DIAMETRE + jeu(MATERIAU, "libre")) / 2, ENFONCEMENT, align=BAS)
    return pion - Pos(0, 0, HAUTEUR - ENFONCEMENT) * trou
